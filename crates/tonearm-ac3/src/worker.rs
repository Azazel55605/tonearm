//! Keep the expensive transform off the thread rendering the next soundscape block.
//! There is at most one outstanding packet. Both channels are bounded and the
//! return channel can hold that packet even if playback stops before collecting it.

use super::{BITRATE, FRAMES, PACKET_BYTES, RATE, STRIDE};
use oxideav_core::{AudioFrame, CodecId, CodecParameters, Encoder, Frame, SampleFormat};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::{self, JoinHandle};
use tonearm_core::{Error, Result};

fn codec_error(error: &oxideav_core::Error) -> Error {
    Error::Device(format!("AC-3 encoder: {error}"))
}

fn codec() -> Result<Box<dyn Encoder>> {
    let mut params = CodecParameters::audio(CodecId::new("ac3"));
    params.channels = Some(6);
    params.sample_rate = Some(RATE);
    params.bit_rate = Some(BITRATE);
    params.sample_format = Some(SampleFormat::F32);
    crate::encoder::make_encoder(&params).map_err(|e| codec_error(&e))
}

fn encode(codec: &mut dyn Encoder, pcm: Vec<u8>) -> Result<(Vec<u8>, Vec<u8>)> {
    let input = Frame::Audio(AudioFrame {
        samples: 1536,
        pts: None,
        data: vec![pcm],
    });
    codec.send_frame(&input).map_err(|e| codec_error(&e))?;
    let packet = codec.receive_packet().map_err(|e| codec_error(&e))?;
    if packet.data.len() != PACKET_BYTES || !packet.data.starts_with(&[0x0b, 0x77]) {
        return Err(Error::Device("Invalid AC-3 syncframe".into()));
    }
    let Frame::Audio(mut frame) = input else {
        unreachable!()
    };
    Ok((frame.data.remove(0), packet.data))
}

enum Job {
    Encode(Vec<u8>),
    Reset(Box<dyn Encoder>),
    Stop,
}

#[derive(Debug)]
pub(super) struct Worker {
    jobs: SyncSender<Job>,
    results: Receiver<Result<(Vec<u8>, Vec<u8>)>>,
    thread: Option<JoinHandle<()>>,
    busy: bool,
}

impl Worker {
    pub(super) fn new() -> Result<Self> {
        let mut encoder = codec()?;
        let (jobs, input) = mpsc::sync_channel(1);
        let (output, results) = mpsc::sync_channel(1);
        let handle = thread::Builder::new()
            .name("tonearm-ac3".into())
            .spawn(move || {
                while let Ok(job) = input.recv() {
                    match job {
                        Job::Encode(pcm) => {
                            if output.send(encode(&mut *encoder, pcm)).is_err() {
                                break;
                            }
                        }
                        Job::Reset(fresh) => encoder = fresh,
                        Job::Stop => break,
                    }
                }
            })
            .map_err(|e| Error::Device(format!("Cannot start AC-3 encoder: {e}")))?;
        Ok(Self {
            jobs,
            results,
            thread: Some(handle),
            busy: false,
        })
    }

    pub(super) fn queued(&self) -> usize {
        usize::from(self.busy) * FRAMES
    }

    fn send(&self, job: Job) -> Result<()> {
        self.jobs
            .send(job)
            .map_err(|_| Error::Device("AC-3 encoder stopped".into()))
    }

    fn receive(&mut self, out: &mut Vec<u8>) -> Result<Vec<u8>> {
        self.busy = false;
        let (mut pcm, packet) = self
            .results
            .recv()
            .map_err(|_| Error::Device("AC-3 encoder stopped".into()))??;
        out.extend_from_slice(&packet);
        pcm.clear();
        Ok(pcm)
    }

    pub(super) fn submit(&mut self, pcm: &mut Vec<u8>, out: &mut Vec<u8>) -> Result<()> {
        let empty = if self.busy {
            self.receive(out)?
        } else {
            Vec::with_capacity(FRAMES * STRIDE)
        };
        self.send(Job::Encode(std::mem::replace(pcm, empty)))?;
        self.busy = true;
        Ok(())
    }

    pub(super) fn reset(&mut self, tail: Option<&mut Vec<u8>>) -> Result<()> {
        if self.busy {
            if let Some(output) = tail {
                self.receive(output)?;
            } else {
                // A seek discards both the outstanding result and the codec history.
                self.busy = false;
                let _ = self.results.recv();
            }
        }
        self.send(Job::Reset(codec()?))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.jobs.send(Job::Stop);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}
