//! The JNI boundary for the Android output and media session. Kotlin supplies an
//! application-scoped bridge before Tauri starts. JNI local references never leave
//! their call frame and the PCM writer runs on the engine thread.

mod media;
pub use media::{
    cast_state, cast_track, event, has_queue, initialize, output, remember, reset, snapshot,
};

use std::sync::OnceLock;

use jni::errors::{Result as JniResult, ThrowRuntimeExAndDefault};
use jni::objects::{Global, JByteArray, JObject, JString};
use jni::{Env, EnvUnowned, JavaVM, jni_mangle, jni_sig, jni_str};
use serde::Deserialize;
use tonearm_core::signal_path::{
    AudioFormat, SampleEncoding, Stage, StageKind, StageProperty, StageStatus,
};
use tonearm_core::{Error, Result};
use tonearm_engine::{AudioOutput, OutputRequest, OutputSession, Samples};

use crate::playback::OutputDevice;

pub const SYSTEM: &str = "android";
type Object = Global<JObject<'static>>;
static BRIDGE: OnceLock<(JavaVM, Object)> = OnceLock::new();

#[jni_mangle("io.github.azazel55605.tonearm.AudioBridge")]
pub fn native_init<'a>(mut unowned: EnvUnowned<'a>, bridge: JObject<'a>, context: JObject<'a>) {
    unowned
        .with_env(|env| -> JniResult<()> {
            rustls_platform_verifier::android::init_with_env(env, context)?;
            let _ = BRIDGE.set((env.get_java_vm()?, env.new_global_ref(bridge)?));
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}

#[jni_mangle("io.github.azazel55605.tonearm.AudioBridge")]
pub fn control<'a>(
    mut unowned: EnvUnowned<'a>,
    _bridge: JObject<'a>,
    command: JString<'a>,
    ms: i64,
) {
    unowned
        .with_env(|env| -> JniResult<()> {
            media::control(&command.try_to_string(env)?, ms);
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}

#[jni_mangle("io.github.azazel55605.tonearm.AudioBridge")]
pub fn load_artwork<'a>(
    mut unowned: EnvUnowned<'a>,
    _bridge: JObject<'a>,
    epoch: i64,
    id: i64,
) -> jni::sys::jbyteArray {
    unowned
        .with_env(|env| -> JniResult<_> {
            match media::artwork(epoch, id) {
                Some(bytes) => Ok(env.byte_array_from_slice(&bytes)?.into_raw()),
                None => Ok(std::ptr::null_mut()),
            }
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

fn with_bridge<T>(call: impl FnOnce(&mut Env, &Object) -> JniResult<T>) -> Result<T> {
    let (vm, bridge) = BRIDGE
        .get()
        .ok_or_else(|| Error::Device("Android audio is starting".into()))?;
    vm.attach_current_thread(|env| call(env, bridge))
        .map_err(|e| Error::Device(e.to_string()))
}

fn string(env: &Env, object: JObject<'_>) -> JniResult<String> {
    env.cast_local::<JString>(object)?.try_to_string(env)
}

#[jni_mangle("io.github.azazel55605.tonearm.AudioBridge")]
pub fn outputs_changed<'a>(mut unowned: EnvUnowned<'a>, _bridge: JObject<'a>) {
    unowned
        .with_env(|_| -> JniResult<()> {
            media::outputs_changed();
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}

pub struct Multicast;
impl Multicast {
    pub fn acquire() -> std::result::Result<Self, String> {
        with_bridge(|env, bridge| {
            env.call_method(
                bridge,
                jni_str!("beginDiscovery"),
                jni_sig!(() -> void),
                &[],
            )?
            .v()
        })
        .map_err(|e| e.to_string())?;
        Ok(Self)
    }
}
impl Drop for Multicast {
    fn drop(&mut self) {
        let _ = with_bridge(|env, bridge| {
            env.call_method(bridge, jni_str!("endDiscovery"), jni_sig!(() -> void), &[])?
                .v()
        });
    }
}

pub fn device_name() -> String {
    with_bridge(|env, bridge| {
        let name = env
            .call_method(bridge, jni_str!("deviceName"), jni_sig!(() -> JString), &[])?
            .l()?;
        string(env, name)
    })
    .unwrap_or_else(|_| "Android".into())
}

pub fn devices() -> Vec<OutputDevice> {
    let mut list = vec![OutputDevice {
        id: SYSTEM.into(),
        name: "Android system output".into(),
        direct: false,
    }];
    let outputs = with_bridge(|env, bridge| {
        let json = env
            .call_method(bridge, jni_str!("devices"), jni_sig!(() -> JString), &[])?
            .l()?;
        string(env, json)
    });
    if let Some(outputs) = outputs
        .ok()
        .and_then(|json| serde_json::from_str::<Vec<OutputDevice>>(&json).ok())
    {
        list.extend(outputs);
    }
    list
}

pub fn prepare() -> std::result::Result<(), String> {
    with_bridge(|env, bridge| {
        env.call_method(bridge, jni_str!("prepare"), jni_sig!(() -> void), &[])?
            .v()
    })
    .map_err(|e| e.to_string())
}

pub struct AndroidOutput(pub String);

impl AudioOutput for AndroidOutput {
    fn open(&mut self, request: OutputRequest) -> Result<Box<dyn OutputSession>> {
        let f = request.format;
        if !matches!(
            f.encoding,
            SampleEncoding::PcmFloat | SampleEncoding::PcmInt
        ) {
            return Err(Error::UnsupportedFormat("Android requires PCM".into()));
        }
        let stream = with_bridge(|env, bridge| {
            let id = env.new_string(&self.0)?;
            let stream = env.call_method(bridge, jni_str!("open"),
                jni_sig!((JString, int, int, int, boolean) -> io.github.azazel55605.tonearm.PcmStream),
                &[(&id).into(), i32::try_from(f.sample_rate).unwrap_or_default().into(),
                  i32::from(f.bit_depth).into(), i32::from(f.channels).into(),
                  (f.encoding == SampleEncoding::PcmFloat).into()])?.l()?;
            if stream.is_null() {
                return Ok(None);
            }
            let bits = env
                .call_method(&stream, jni_str!("getBits"), jni_sig!(() -> int), &[])?
                .i()?;
            let rate = env
                .call_method(&stream, jni_str!("getRate"), jni_sig!(() -> int), &[])?
                .i()?;
            let floating = env
                .call_method(
                    &stream,
                    jni_str!("getFloating"),
                    jni_sig!(() -> boolean),
                    &[],
                )?
                .z()?;
            Ok(Some((env.new_global_ref(stream)?, bits, rate, floating)))
        })?;
        let Some((stream, bits, rate, floating)) = stream else {
            return Err(Error::UnsupportedFormat(
                "Android refused this PCM format".into(),
            ));
        };
        let container = u8::try_from(bits)
            .ok()
            .filter(|b| matches!(b, 16 | 24 | 32))
            .ok_or_else(|| Error::Device("Android returned an invalid PCM container".into()))?;
        Ok(Box::new(Session {
            format: AudioFormat {
                sample_rate: u32::try_from(rate)
                    .map_err(|_| Error::Device("Invalid Android sample rate".into()))?,
                encoding: if floating {
                    SampleEncoding::PcmFloat
                } else {
                    SampleEncoding::PcmInt
                },
                bit_depth: if floating || f.encoding == SampleEncoding::PcmFloat {
                    container
                } else {
                    container.min(f.bit_depth)
                },
                ..f
            },
            stream,
            container,
            bytes: Vec::new(),
            transfer: None,
            report_changed: false,
            route_changed: false,
        }))
    }
}

struct Session {
    format: AudioFormat,
    container: u8,
    stream: Object,
    bytes: Vec<i8>,
    transfer: Option<(Global<JByteArray<'static>>, usize)>,
    report_changed: bool,
    route_changed: bool,
}

impl Session {
    fn simple(&self, method: &jni::strings::JNIStr) -> Result<()> {
        with_bridge(|env, _| {
            env.call_method(&self.stream, method, jni_sig!(() -> void), &[])?
                .v()
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.simple(jni_str!("close"));
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Route {
    name: String,
    usb_mixer: Option<String>,
    bluetooth: bool,
    buffer_ms: u64,
    underruns: u32,
    rate: u32,
    bits: u8,
    channels: u16,
}

impl OutputSession for Session {
    fn release_on_stop(&self) -> bool {
        true
    }

    fn accepted_format(&self) -> AudioFormat {
        self.format
    }

    fn write(&mut self, samples: Samples<'_>) -> Result<()> {
        crate::android_pcm::pack(
            &mut self.bytes,
            self.format.bit_depth,
            self.container,
            samples,
        );
        let change = with_bridge(|env, _| {
            let len = self.bytes.len();
            if self
                .transfer
                .as_ref()
                .is_none_or(|(_, capacity)| *capacity < len)
            {
                let array = JByteArray::new(env, len)?;
                self.transfer = Some((env.new_global_ref(array)?, len));
            }
            let (array, _) = self.transfer.as_ref().expect("transfer buffer initialized");
            let array: &JByteArray = array.as_ref();
            array.set_region(env, 0, &self.bytes)?;
            env.call_method(
                &self.stream,
                jni_str!("write"),
                jni_sig!((byte[], int) -> int),
                &[array.into(), i32::try_from(len).unwrap_or(i32::MAX).into()],
            )?
            .i()
        })?;
        self.report_changed |= change == 1;
        self.route_changed |= change == 2;
        Ok(())
    }

    fn take_report_change(&mut self) -> bool {
        std::mem::take(&mut self.report_changed)
    }

    fn needs_reopen(&self) -> bool {
        self.route_changed
    }

    fn set_paused(&mut self, paused: bool) -> Result<()> {
        with_bridge(|env, _| {
            env.call_method(
                &self.stream,
                jni_str!("pause"),
                jni_sig!((boolean) -> void),
                &[paused.into()],
            )?
            .v()
        })
    }
    fn flush(&mut self) -> Result<()> {
        self.simple(jni_str!("flush"))
    }
    fn drain(&mut self) -> Result<()> {
        self.simple(jni_str!("drain"))
    }

    fn signal_path_stage(&self) -> Stage {
        let json = with_bridge(|env, _| {
            let json = env
                .call_method(
                    &self.stream,
                    jni_str!("report"),
                    jni_sig!(() -> JString),
                    &[],
                )?
                .l()?;
            string(env, json)
        });
        let mut stage = Stage::new(StageKind::Output, StageStatus::Unknown, "Android audio");
        stage.input = Some(self.format);
        if let Some(route) = json
            .ok()
            .and_then(|s| serde_json::from_str::<Route>(&s).ok())
        {
            stage.summary = route.name;
            stage.properties = vec![
                StageProperty::new(
                    "trackSampleRate",
                    Some(self.format.sample_rate.to_string()),
                    Some(route.rate.to_string()),
                ),
                StageProperty::new(
                    "containerBits",
                    Some(self.container.to_string()),
                    Some(route.bits.to_string()),
                ),
                StageProperty::new(
                    "trackChannels",
                    Some(self.format.channels.to_string()),
                    Some(route.channels.to_string()),
                ),
            ];
            stage.properties.push(StageProperty::new(
                "outputBufferMs",
                None::<String>,
                Some(route.buffer_ms.to_string()),
            ));
            stage.properties.push(StageProperty::new(
                "underruns",
                None::<String>,
                Some(route.underruns.to_string()),
            ));
            if let Some(mode) = &route.usb_mixer {
                stage.properties.push(StageProperty::new(
                    "usbMixer",
                    Some(mode.as_str()),
                    Some(mode.as_str()),
                ));
            }
            if route.usb_mixer.as_deref() == Some("Bit-perfect") {
                stage.status = StageStatus::BitPerfect;
                stage.output = Some(AudioFormat {
                    sample_rate: route.rate,
                    channels: route.channels,
                    ..self.format
                });
            } else {
                stage.status = StageStatus::Modified;
                stage.notes.push(if route.bluetooth {
                    "AudioTrack reports PCM sent to Android. Android negotiates the Bluetooth codec and wireless format with the headphones."
                } else {
                    "AudioTrack reports PCM sent to Android. The shared mixer controls the final device format and volume."
                }.into());
            }
        }
        stage
    }
}
