//! The JNI boundary for the Android output and media session. Kotlin supplies an
//! application-scoped bridge before Tauri starts. JNI local references never leave
//! their call frame and the PCM writer runs on the engine thread.

mod media;
pub use media::{
    cast_state, cast_track, event, has_queue, initialize, output, remember, reset, snapshot,
};

use std::sync::OnceLock;

use jni::errors::{Result as JniResult, ThrowRuntimeExAndDefault};
use jni::objects::{Global, JByteBuffer, JObject, JString};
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

fn read_json(method: &jni::strings::JNIStr) -> std::result::Result<serde_json::Value, String> {
    let json = with_bridge(|env, bridge| {
        let value = env
            .call_method(bridge, method, jni_sig!(() -> JString), &[])?
            .l()?;
        string(env, value)
    })
    .map_err(|e| e.to_string())?;
    serde_json::from_str(&json).map_err(|e| e.to_string())
}

pub fn settings() -> std::result::Result<serde_json::Value, String> {
    read_json(jni_str!("settings"))
}

pub fn configure(mode: &str, max_rate: i32) -> std::result::Result<bool, String> {
    with_bridge(|env, bridge| {
        let mode = env.new_string(mode)?;
        env.call_method(
            bridge,
            jni_str!("configure"),
            jni_sig!((JString, int) -> boolean),
            &[(&mode).into(), max_rate.into()],
        )?
        .z()
    })
    .map_err(|e| e.to_string())
}

pub fn copy_audio_report(report: &str) -> std::result::Result<(), String> {
    with_bridge(|env, bridge| {
        let text = env.new_string(report)?;
        env.call_method(
            bridge,
            jni_str!("copyAudioReport"),
            jni_sig!((JString) -> void),
            &[(&text).into()],
        )?
        .v()
    })
    .map_err(|e| e.to_string())
}

pub fn diagnostics(casting: bool) -> std::result::Result<serde_json::Value, String> {
    let mut report = read_json(jni_str!("diagnostics"))?;
    report["playback"] = media::playback_diagnostics();
    report["casting"] = casting.into();
    Ok(report)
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
    transfer: Option<(Global<JByteBuffer<'static>>, usize)>,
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
struct HardwarePcm {
    rate: u32,
    bits: u8,
    channels: u16,
    floating: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Route {
    name: String,
    usb_mixer: Option<String>,
    bluetooth: bool,
    buffer_ms: u64,
    underruns: Option<u32>,
    backend: String,
    sharing: String,
    hardware: Option<HardwarePcm>,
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
        let len = samples.len() * usize::from(self.container / 8);
        let size =
            i32::try_from(len).map_err(|_| Error::Device("PCM block is too large".into()))?;
        if len == 0 {
            return Ok(());
        }
        let change = with_bridge(|env, _| {
            if self
                .transfer
                .as_ref()
                .is_none_or(|(_, capacity)| *capacity < len)
            {
                let obj = env
                    .call_static_method(
                        jni_str!("java/nio/ByteBuffer"),
                        jni_str!("allocateDirect"),
                        jni_sig!((int) -> java.nio.ByteBuffer),
                        &[size.into()],
                    )?
                    .l()?;
                let buffer = env.cast_local::<JByteBuffer>(obj)?;
                self.transfer = Some((env.new_global_ref(buffer)?, len));
            }
            let (buffer, _) = self.transfer.as_ref().expect("transfer buffer initialized");
            let buffer: &JByteBuffer = buffer.as_ref();
            let address = env.get_direct_buffer_address(buffer)?;
            // SAFETY: this JVM-owned direct buffer has at least len bytes and is held by a
            // global reference. Only this engine thread accesses its bytes. The synchronous
            // Android write finishes before the next fill and never retains the slice.
            #[allow(unsafe_code)]
            let bytes = unsafe { std::slice::from_raw_parts_mut(address, len) };
            crate::android_pcm::pack(bytes, self.format.bit_depth, self.container, samples);
            env.call_method(
                &self.stream,
                jni_str!("write"),
                jni_sig!((java.nio.ByteBuffer, int) -> int),
                &[buffer.into(), size.into()],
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
            let reported =
                |key, value: String| StageProperty::new(key, None::<String>, Some(value));
            stage.properties.extend([
                reported("outputBufferMs", route.buffer_ms.to_string()),
                reported("backend", route.backend),
                reported("sharing", route.sharing.clone()),
                StageProperty::new(
                    "underruns",
                    None::<String>,
                    route.underruns.map(|n| n.to_string()),
                ),
            ]);
            let mut hardware_differs = false;
            if let Some(hw) = route.hardware {
                hardware_differs = hw.rate != route.rate
                    || hw.channels != route.channels
                    || hw.bits != route.bits
                    || hw.floating != (self.format.encoding == SampleEncoding::PcmFloat);
                stage.properties.extend([
                    reported("hardwareSampleRate", hw.rate.to_string()),
                    reported("hardwareContainerBits", hw.bits.to_string()),
                    reported("hardwareChannels", hw.channels.to_string()),
                ]);
            }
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
                stage.status =
                    if route.sharing == "Exclusive" && !hardware_differs && !route.bluetooth {
                        StageStatus::Unknown
                    } else {
                        StageStatus::Modified
                    };
                stage.notes.push(if route.bluetooth {
                    "The stream format is PCM sent to Android. Android negotiates the wireless codec and format with the headphones."
                } else {
                    "The stream format is PCM sent to Android. Android has not confirmed a bit-perfect path to this device."
                }.into());
            }
        }
        stage
    }
}
