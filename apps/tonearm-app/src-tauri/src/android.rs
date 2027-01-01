//! The JNI boundary for the Android output and media session. Kotlin supplies an
//! application-scoped bridge before Tauri starts. JNI local references never leave
//! their call frame and the PCM writer runs on the engine thread.

mod auto;
pub(crate) use auto::invalidate as cancel_car;
mod media;

/// Both Tauri path APIs resolve to Context.dataDir on Android. Serialize
/// cold starts so two simultaneous binds never open a second downloads writer.
static STATE: OnceLock<crate::AppState> = OnceLock::new();
pub fn state() -> Option<&'static crate::AppState> {
    STATE.get()
}

pub fn ensure_state(dir: &std::path::Path) -> std::io::Result<&'static crate::AppState> {
    static INIT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = INIT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(s) = state() {
        return Ok(s);
    }
    let s = crate::build_state(dir.to_owned(), dir, media::app)?;
    let shared = STATE.get_or_init(|| s);
    media::start_reporting();
    Ok(shared)
}

pub use media::{
    cast_state, cast_track, cast_volume, device_lost, event, has_queue, initialize, output,
    queue_position, refresh_heart, remember, reset, restore_local_media, sleep_timer, snapshot,
    tv_compact, tv_queue, tv_reload, tv_seeking, tv_unwatch, tv_watch,
};

use std::sync::OnceLock;

use jni::errors::{Result as JniResult, ThrowRuntimeExAndDefault};
use jni::objects::{Global, JByteArray, JByteBuffer, JObject, JString};
use jni::{Env, EnvUnowned, JavaVM, jni_mangle, jni_sig, jni_str};
use serde::Deserialize;
use tonearm_ac3::Ac3;
use tonearm_core::signal_path::{
    AudioFormat, SampleEncoding, Stage, StageKind, StageProperty, StageStatus,
};
use tonearm_core::{Error, Result};
use tonearm_engine::{AudioOutput, OutputRequest, OutputSession, Samples};

use crate::playback::OutputDevice;

pub const SYSTEM: &str = "android";
type Object = Global<JObject<'static>>;
static BRIDGE: OnceLock<(JavaVM, Object)> = OnceLock::new();
static TELEVISION: OnceLock<bool> = OnceLock::new();

pub fn television() -> bool {
    TELEVISION.get().copied().unwrap_or(false)
}

#[jni_mangle("com.tonearm.player.AudioBridge")]
pub fn native_init<'a>(
    mut unowned: EnvUnowned<'a>,
    bridge: JObject<'a>,
    context: JObject<'a>,
    television: jni::sys::jboolean,
) {
    unowned
        .with_env(|env| -> JniResult<()> {
            rustls_platform_verifier::android::init_with_env(env, context)?;
            let _ = TELEVISION.set(television);
            let _ = BRIDGE.set((env.get_java_vm()?, env.new_global_ref(bridge)?));
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}

#[jni_mangle("com.tonearm.player.AudioBridge")]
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

#[jni_mangle("com.tonearm.player.AudioBridge")]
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

#[jni_mangle("com.tonearm.player.AudioBridge")]
pub fn outputs_changed<'a>(mut unowned: EnvUnowned<'a>, _bridge: JObject<'a>) {
    unowned
        .with_env(|_| -> JniResult<()> {
            media::outputs_changed();
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}

#[jni_mangle("com.tonearm.player.AudioBridge")]
pub fn scene_requested<'a>(mut unowned: EnvUnowned<'a>, _bridge: JObject<'a>) {
    unowned
        .with_env(|_| -> JniResult<()> {
            if let Some(s) = state() {
                s.scenes.refresh();
            }
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}

#[jni_mangle("com.tonearm.player.AudioBridge")]
pub fn music_card_changed<'a>(mut unowned: EnvUnowned<'a>, _bridge: JObject<'a>) {
    use tauri::Emitter;
    unowned
        .with_env(|_| -> JniResult<()> {
            if let Some(app) = media::app() {
                let _ = app.emit("music-card-changed", ());
            }
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}

#[jni_mangle("com.tonearm.player.AudioBridge")]
pub fn decode_music_card<'a>(
    mut unowned: EnvUnowned<'a>,
    _bridge: JObject<'a>,
    pixels: JByteArray<'a>,
    width: i32,
    height: i32,
) -> jni::sys::jstring {
    unowned
        .with_env(|env| -> JniResult<_> {
            let luma = env.convert_byte_array(&pixels)?;
            let code = crate::music_cards::scanner::decode(
                &luma,
                width.try_into().unwrap_or_default(),
                height.try_into().unwrap_or_default(),
            );
            Ok(env.new_string(code.unwrap_or_default())?.into_raw())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

pub fn library_tool(action: serde_json::Value) -> std::result::Result<serde_json::Value, String> {
    let reply: serde_json::Value = serde_json::from_str(&read_for_output(
        jni_str!("libraryTool"),
        &action.to_string(),
    )?)
    .map_err(|e| e.to_string())?;
    if let Some(error) = reply["error"].as_str() {
        return Err(error.to_owned());
    }
    Ok(reply)
}

pub fn music_card(action: &str) -> std::result::Result<serde_json::Value, String> {
    serde_json::from_str(&read_for_output(jni_str!("musicCard"), action)?)
        .map_err(|e| e.to_string())
}

pub fn take_scene() -> Option<String> {
    with_bridge(|env, bridge| {
        let token = env
            .call_method(bridge, jni_str!("takeScene"), jni_sig!(() -> JString), &[])?
            .l()?;
        string(env, token)
    })
    .ok()
    .filter(|s| !s.is_empty())
}

pub fn scene_shortcuts(json: &str) {
    let _ = with_bridge(|env, bridge| {
        let data = env.new_string(json)?;
        env.call_method(
            bridge,
            jni_str!("sceneShortcuts"),
            jni_sig!((JString) -> void),
            &[(&data).into()],
        )?
        .v()
    });
}

pub fn usb_ready(id: &str) -> bool {
    with_bridge(|env, bridge| {
        let device = env.new_string(id)?;
        env.call_method(
            bridge,
            jni_str!("sceneUsbReady"),
            jni_sig!((JString) -> boolean),
            &[(&device).into()],
        )?
        .z()
    })
    .unwrap_or(false)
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

pub fn download_conditions() -> i32 {
    with_bridge(|env, bridge| {
        env.call_method(
            bridge,
            jni_str!("downloadConditions"),
            jni_sig!(() -> int),
            &[],
        )?
        .i()
    })
    .unwrap_or(0)
}

pub fn download_wifi() -> bool {
    with_bridge(|env, bridge| {
        env.call_method(
            bridge,
            jni_str!("downloadWifi"),
            jni_sig!(() -> boolean),
            &[],
        )?
        .z()
    })
    .unwrap_or(false)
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

pub fn cancel_weather() {
    let _ = with_bridge(|env, bridge| {
        env.call_method(bridge, jni_str!("cancelWeather"), jni_sig!(() -> void), &[])?;
        Ok(())
    });
}
pub fn weather_location() -> std::result::Result<serde_json::Value, String> {
    read_json(jni_str!("weatherLocation"))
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

fn read_for_output(method: &jni::strings::JNIStr, id: &str) -> std::result::Result<String, String> {
    with_bridge(|env, bridge| {
        let id = env.new_string(id)?;
        let value = env
            .call_method(
                bridge,
                method,
                jni_sig!((JString) -> JString),
                &[(&id).into()],
            )?
            .l()?;
        string(env, value)
    })
    .map_err(|e| e.to_string())
}

pub fn pick_folder() -> std::result::Result<String, String> {
    with_bridge(|env, bridge| {
        let v = env
            .call_method(
                bridge,
                jni_str!("pickMusicFolder"),
                jni_sig!(() -> JString),
                &[],
            )?
            .l()?;
        string(env, v)
    })
    .map_err(|e| e.to_string())
}
pub fn folder_children(uri: &str) -> std::result::Result<String, String> {
    read_for_output(jni_str!("musicFolderChildren"), uri)
}
pub fn release_folder(uri: &str) -> std::result::Result<(), String> {
    with_bridge(|env, bridge| {
        let uri = env.new_string(uri)?;
        env.call_method(
            bridge,
            jni_str!("releaseMusicFolder"),
            jni_sig!((JString) -> void),
            &[(&uri).into()],
        )?
        .v()
    })
    .map_err(|e| e.to_string())
}
pub fn open_document(uri: &str) -> std::result::Result<std::fs::File, String> {
    use std::os::fd::FromRawFd;
    let fd = with_bridge(|env, bridge| {
        let uri = env.new_string(uri)?;
        env.call_method(
            bridge,
            jni_str!("openMusicDocument"),
            jni_sig!((JString) -> int),
            &[(&uri).into()],
        )?
        .i()
    })
    .map_err(|e| e.to_string())?;
    if fd < 0 {
        return Err("The storage provider couldn't open the file.".into());
    }
    // SAFETY: ParcelFileDescriptor.detachFd transfers ownership of this newly opened descriptor.
    // The returned File is its sole owner and closes it on drop.
    #[allow(unsafe_code)]
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

/// Stable profile keys in preference order. Android can renumber a USB or Bluetooth port.
pub fn sound_keys(id: &str) -> Vec<String> {
    read_for_output(jni_str!("soundOutputKeys"), id)
        .ok()
        .and_then(|json| serde_json::from_str::<Vec<String>>(&json).ok())
        .filter(|keys| !keys.is_empty())
        .unwrap_or_else(|| vec![id.to_owned()])
}

pub fn settings(id: &str) -> std::result::Result<serde_json::Value, String> {
    serde_json::from_str(&read_for_output(jni_str!("settings"), id)?).map_err(|e| e.to_string())
}

pub fn configure(id: &str, mode: &str, max_rate: i32) -> std::result::Result<bool, String> {
    with_bridge(|env, bridge| {
        let id = env.new_string(id)?;
        let mode = env.new_string(mode)?;
        env.call_method(
            bridge,
            jni_str!("configure"),
            jni_sig!((JString, JString, int) -> boolean),
            &[(&id).into(), (&mode).into(), max_rate.into()],
        )?
        .z()
    })
    .map_err(|e| e.to_string())
}

pub fn automatic_output(current: &str) -> std::result::Result<String, String> {
    read_for_output(jni_str!("automaticOutput"), current)
}

pub fn start_routing(previous: &str) {
    let _ = with_bridge(|env, bridge| {
        let id = env.new_string(previous)?;
        env.call_method(
            bridge,
            jni_str!("startRouting"),
            jni_sig!((JString) -> void),
            &[(&id).into()],
        )?
        .v()
    });
}

pub fn refresh_outputs() {
    let _ = with_bridge(|env, bridge| {
        env.call_method(
            bridge,
            jni_str!("refreshOutputs"),
            jni_sig!(() -> void),
            &[],
        )?
        .v()
    });
}

pub fn select_output(id: &str, manual: bool) -> std::result::Result<(), String> {
    with_bridge(|env, bridge| {
        let id = env.new_string(id)?;
        env.call_method(
            bridge,
            jni_str!("selectOutput"),
            jni_sig!((JString, boolean) -> void),
            &[(&id).into(), manual.into()],
        )?
        .v()
    })
    .map_err(|e| e.to_string())
}

pub fn bluetooth_settings(id: &str) -> std::result::Result<serde_json::Value, String> {
    serde_json::from_str(&read_for_output(jni_str!("bluetoothSettings"), id)?)
        .map_err(|e| e.to_string())
}

pub fn configure_bluetooth(id: &str, policy: &str) -> std::result::Result<(), String> {
    let message = with_bridge(|env, bridge| {
        let id = env.new_string(id)?;
        let policy = env.new_string(policy)?;
        let value = env
            .call_method(
                bridge,
                jni_str!("configureBluetooth"),
                jni_sig!((JString,JString) -> JString),
                &[(&id).into(), (&policy).into()],
            )?
            .l()?;
        string(env, value)
    })
    .map_err(|e| e.to_string())?;
    if message.is_empty() {
        Ok(())
    } else {
        Err(message)
    }
}

pub fn authorize_usb(id: &str) -> std::result::Result<(), String> {
    let message = with_bridge(|env, bridge| {
        let id = env.new_string(id)?;
        let value = env
            .call_method(
                bridge,
                jni_str!("authorizeUsb"),
                jni_sig!((JString) -> JString),
                &[(&id).into()],
            )?
            .l()?;
        string(env, value)
    })
    .map_err(|e| e.to_string())?;
    if message.is_empty() {
        Ok(())
    } else {
        Err(message)
    }
}

pub fn tile_state() -> std::result::Result<serde_json::Value, String> {
    let text = with_bridge(|env, bridge| {
        let value = env
            .call_method(bridge, jni_str!("tileState"), jni_sig!(() -> JString), &[])?
            .l()?;
        string(env, value)
    })
    .map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

pub fn appearance(light: bool, immersive: bool) -> std::result::Result<(), String> {
    with_bridge(|env, bridge| {
        env.call_method(
            bridge,
            jni_str!("appearance"),
            jni_sig!((boolean, boolean) -> void),
            &[light.into(), immersive.into()],
        )?
        .v()
    })
    .map_err(|e| e.to_string())
}

pub fn add_tile() -> std::result::Result<(), String> {
    with_bridge(|env, bridge| {
        env.call_method(bridge, jni_str!("addTile"), jni_sig!(() -> void), &[])?
            .v()
    })
    .map_err(|e| e.to_string())
}

pub fn share_text(title: &str, text: &str) -> std::result::Result<(), String> {
    with_bridge(|env, bridge| {
        let title = env.new_string(title)?;
        let text = env.new_string(text)?;
        env.call_method(
            bridge,
            jni_str!("shareText"),
            jni_sig!((JString, JString) -> void),
            &[(&title).into(), (&text).into()],
        )?
        .v()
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

pub struct AndroidOutput(pub String, pub Option<String>);
pub fn resume_profile(id: &str) -> Option<String> {
    read_for_output(jni_str!("resumeProfile"), id)
        .ok()
        .filter(|v| !v.is_empty())
}

impl AudioOutput for AndroidOutput {
    fn supports_surround(&self, channels: u16) -> bool {
        with_bridge(|env, bridge| {
            let id = env.new_string(&self.0)?;
            env.call_method(
                bridge,
                jni_str!("supportsSurround"),
                jni_sig!((JString, int) -> boolean),
                &[(&id).into(), i32::from(channels).into()],
            )?
            .z()
        })
        .unwrap_or(false)
    }

    #[allow(clippy::too_many_lines)]
    fn open(&mut self, request: OutputRequest) -> Result<Box<dyn OutputSession>> {
        if let Some(key) = &self.1
            && resume_profile(&self.0).as_ref() != Some(key)
        {
            return Err(Error::Device("The active headphones changed.".into()));
        }
        let f = request.format;
        if !matches!(
            f.encoding,
            SampleEncoding::PcmFloat | SampleEncoding::PcmInt
        ) {
            return Err(Error::UnsupportedFormat("Android requires PCM".into()));
        }
        let stream = with_bridge(|env, bridge| {
            let id = env.new_string(&self.0)?;
            let stream = env
                .call_method(
                    bridge,
                    if self.1.is_some() {
                        jni_str!("openGuarded")
                    } else {
                        jni_str!("open")
                    },
                    jni_sig!((JString, int, int, int, boolean) -> com.tonearm.player.PcmStream),
                    &[
                        (&id).into(),
                        i32::try_from(f.sample_rate).unwrap_or_default().into(),
                        i32::from(f.bit_depth).into(),
                        i32::from(f.channels).into(),
                        (f.encoding == SampleEncoding::PcmFloat).into(),
                    ],
                )?
                .l()?;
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
            let ac3 = env
                .call_method(&stream, jni_str!("getAc3"), jni_sig!(() -> boolean), &[])?
                .z()?;
            let precision = env
                .call_method(
                    &stream,
                    jni_str!("getPrecisionBits"),
                    jni_sig!(() -> int),
                    &[],
                )?
                .i()?;
            Ok(Some((
                env.new_global_ref(stream)?,
                bits,
                precision,
                rate,
                floating,
                ac3,
            )))
        })?;
        let Some((stream, bits, precision, rate, floating, ac3)) = stream else {
            return Err(Error::UnsupportedFormat(
                "Android refused this PCM format".into(),
            ));
        };
        self.1 = None;
        let container = u8::try_from(bits)
            .ok()
            .filter(|b| matches!(b, 16 | 24 | 32))
            .ok_or_else(|| Error::Device("Android returned an invalid PCM container".into()))?;
        let precision = u8::try_from(precision)
            .ok()
            .filter(|b| (1..=container).contains(b))
            .ok_or_else(|| Error::Device("Invalid Android PCM precision".into()))?;
        let mut session = Session {
            ac3: None,
            format: AudioFormat {
                sample_rate: u32::try_from(rate)
                    .map_err(|_| Error::Device("Invalid Android sample rate".into()))?,
                encoding: if floating {
                    SampleEncoding::PcmFloat
                } else {
                    SampleEncoding::PcmInt
                },
                bit_depth: if floating || f.encoding == SampleEncoding::PcmFloat {
                    precision
                } else {
                    precision.min(f.bit_depth)
                },
                ..f
            },
            stream,
            container,
            transfer: None,
            report_changed: false,
            route_changed: false,
        };
        if ac3 {
            session.enable_ac3()?;
        }
        Ok(Box::new(session))
    }
}

struct Session {
    ac3: Option<Ac3>,
    format: AudioFormat,
    container: u8,
    stream: Object,
    transfer: Option<(Global<JByteBuffer<'static>>, usize)>,
    report_changed: bool,
    route_changed: bool,
}

impl Session {
    fn enable_ac3(&mut self) -> Result<()> {
        if self.format.encoding != SampleEncoding::PcmFloat
            || self.format.channels != 6
            || self.format.sample_rate != tonearm_ac3::RATE
        {
            return Err(Error::Device("Invalid AC-3 input format".into()));
        }
        self.ac3 = Some(Ac3::new()?);
        Ok(())
    }

    /// None drains the encoder tail through the same bounded JNI transfer.
    fn send(&mut self, input: Option<Samples<'_>>) -> Result<()> {
        enum Block<'a> {
            Pcm(Samples<'a>),
            Encoded(&'a [u8]),
        }
        let block = match (&mut self.ac3, input) {
            (None, Some(samples)) => Block::Pcm(samples),
            (None, None) => return Ok(()),
            (Some(codec), Some(Samples::Float(s))) => Block::Encoded(codec.push(s)?),
            (Some(codec), None) => Block::Encoded(codec.finish()?),
            (Some(_), Some(Samples::Int(_))) => {
                return Err(Error::Device("Expected float PCM for AC-3".into()));
            }
        };
        let len = match block {
            Block::Pcm(s) => s.len() * usize::from(self.container / 8),
            Block::Encoded(bytes) => bytes.len(),
        };
        let size =
            i32::try_from(len).map_err(|_| Error::Device("Audio block is too large".into()))?;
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
            match block {
                Block::Pcm(samples) => {
                    crate::android_pcm::pack(bytes, self.format.bit_depth, self.container, samples);
                }
                Block::Encoded(packets) => bytes.copy_from_slice(packets),
            }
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

    fn route(&self) -> Option<Route> {
        with_bridge(|env, _| {
            let json = env
                .call_method(
                    &self.stream,
                    jni_str!("report"),
                    jni_sig!(() -> JString),
                    &[],
                )?
                .l()?;
            string(env, json)
        })
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok())
    }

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
struct WirelessFormat {
    name: String,
    rate: Option<u32>,
    bits: Option<u8>,
}

#[derive(Deserialize)]
struct WirelessLink {
    active: Option<WirelessFormat>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Route {
    name: String,
    usb_mixer: Option<String>,
    usb_unity_gain: Option<bool>,
    wireless: Option<WirelessLink>,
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
        self.send(Some(samples))
    }

    fn playback_delay_ms(&self) -> Option<u64> {
        let queued = with_bridge(|env, _| {
            env.call_method(
                &self.stream,
                jni_str!("queuedMs"),
                jni_sig!(() -> long),
                &[],
            )?
            .j()
        })
        .ok()?;
        Some(u64::try_from(queued).ok()? + self.ac3.as_ref().map_or(0, Ac3::delay_ms))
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
        if let Some(codec) = &mut self.ac3 {
            codec.reset()?;
        }
        self.simple(jni_str!("flush"))
    }
    fn drain(&mut self) -> Result<()> {
        if !self.route_changed {
            self.send(None)?;
        }
        if self.route_changed {
            return Ok(());
        }
        self.simple(jni_str!("drain"))
    }

    fn signal_path_stage(&self) -> Stage {
        let mut stage = Stage::new(StageKind::Output, StageStatus::Unknown, "Android audio");
        stage.input = Some(self.format);
        if let Some(route) = self.route() {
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
            if self.ac3.is_some() {
                stage.properties.retain(|p| p.key != "containerBits");
                return encoded_stage(stage);
            }
            if let Some(active) = route.wireless.and_then(|link| link.active) {
                stage
                    .properties
                    .push(reported("wirelessCodec", active.name));
                if let Some(rate) = active.rate {
                    stage
                        .properties
                        .push(reported("wirelessSampleRate", rate.to_string()));
                }
                if let Some(bits) = active.bits {
                    stage
                        .properties
                        .push(reported("wirelessBitDepth", bits.to_string()));
                }
            }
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
            if route.usb_mixer.as_deref() == Some("Bit-perfect")
                || route.usb_unity_gain == Some(true)
            {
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
                stage.notes.push(if route.usb_unity_gain == Some(false) {
                    "Tonearm applies the phone’s media volume before sending PCM directly to the USB DAC."
                } else if route.bluetooth {
                    "The stream format is PCM sent to Android. Android negotiates the wireless codec and format with the headphones."
                } else {
                    "The stream format is PCM sent to Android. Android has not confirmed a bit-perfect path to this device."
                }.into());
            }
        } else if self.ac3.is_some() {
            return encoded_stage(stage);
        }
        stage
    }
}

fn encoded_stage(mut stage: Stage) -> Stage {
    stage.status = StageStatus::Modified;
    stage.summary.push_str(" · HDMI AC-3 5.1");
    stage.properties.extend([
        StageProperty::new("outputCodec", None::<String>, Some("AC-3")),
        StageProperty::new(
            "bitrate",
            None::<String>,
            Some(tonearm_ac3::BITRATE.to_string()),
        ),
    ]);
    stage.notes.push("Tonearm encodes the six-channel mix in real time as lossy AC-3 at 48 kHz and 640 kbps for HDMI.".into());
    stage
}

pub fn download_active(active: bool) {
    let _ = with_bridge(|env, bridge| {
        env.call_method(
            bridge,
            jni_str!("downloadActive"),
            jni_sig!((boolean)->void),
            &[active.into()],
        )?
        .v()
    });
}
pub fn download_allowed() -> bool {
    with_bridge(|env, bridge| {
        env.call_method(
            bridge,
            jni_str!("downloadAllowed"),
            jni_sig!(() -> boolean),
            &[],
        )?
        .z()
    })
    .unwrap_or(false)
}
