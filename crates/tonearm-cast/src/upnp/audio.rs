use super::UpnpInfo;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    #[default]
    Auto,
    Original,
    Flac,
    Wav,
    Mp3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    pub format: Format,
    pub max_rate: Option<u32>,
    pub max_depth: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_channels: Option<u8>,
}

impl Limits {
    pub fn valid(self) -> bool {
        matches!(
            self.max_rate,
            None | Some(44_100 | 48_000 | 88_200 | 96_000 | 176_400 | 192_000 | 352_800 | 384_000)
        ) && matches!(self.max_depth, None | Some(16 | 24))
            && matches!(self.max_channels, None | Some(2 | 6 | 8))
    }
}

/// A bounded, HTTP-safe representation of the receiver's audio capabilities.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    pub limits: Limits,
    pub stereo: bool,
    pub sonos: bool,
    pub wav_channels: Option<u8>,
    pub accepts: Vec<String>,
}

impl UpnpInfo {
    pub fn is_sonos(&self) -> bool {
        self.sonos.is_some() || self.model.as_deref().is_some_and(sonos_model)
    }

    pub fn policy(&self, mut limits: Limits) -> Policy {
        let sonos = self.is_sonos();
        if sonos {
            limits.max_rate.get_or_insert(48_000);
            limits.max_depth.get_or_insert(24);
        }
        let mut accepts = self.audio.clone();
        if sonos && accepts.is_empty() {
            accepts = [
                "audio/flac",
                "audio/mpeg",
                "audio/mp4",
                "audio/wav",
                "audio/ogg",
                "audio/aiff",
            ]
            .map(str::to_owned)
            .to_vec();
        }
        Policy {
            limits,
            stereo: sonos,
            sonos,
            wav_channels: self.wav_channels,
            accepts,
        }
    }
}

pub(super) fn sonos_model(model: &str) -> bool {
    let name = model.to_ascii_lowercase();
    name.contains("sonos") || name.contains("symfonisk")
}

fn canonical(mime: &str) -> &str {
    match mime {
        "audio/x-flac" => "audio/flac",
        "audio/x-wav" | "audio/wave" => "audio/wav",
        "audio/x-aiff" => "audio/aiff",
        "audio/mp3" => "audio/mpeg",
        "audio/x-m4a" => "audio/mp4",
        "application/ogg" => "audio/ogg",
        _ => mime,
    }
}

/// Some renderers, including Sonos, inspect the URL before requesting
/// headers. Name the delivered representation, even for transcoded files.
pub(crate) fn audio_suffix(mime: &str) -> &'static str {
    match canonical(mime) {
        "audio/flac" => ".flac",
        "audio/wav" => ".wav",
        "audio/mpeg" => ".mp3",
        "audio/mp4" => ".m4a",
        "audio/aac" | "audio/x-aac" => ".aac",
        "audio/ogg" => ".ogg",
        "audio/aiff" => ".aiff",
        "audio/x-ms-wma" => ".wma",
        _ => "",
    }
}

impl Policy {
    /// One conservative retry for a Sonos auto selection. Keep the user's
    /// rate limit and bind the new representation to its own media grant.
    pub(crate) fn sonos_retry(&self) -> Option<Self> {
        (self.limits.format == Format::Auto).then(|| Self {
            limits: Limits {
                format: Format::Wav,
                max_rate: Some(self.limits.max_rate.unwrap_or(48_000).min(48_000)),
                max_depth: Some(16),
                max_channels: Some(2),
            },
            stereo: true,
            sonos: true,
            wav_channels: None,
            accepts: vec!["audio/wav".into()],
        })
    }

    /// For an app-hosted relay the server never receives a LAN address.
    pub fn query(&self) -> String {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        if let Some(rate) = self.limits.max_rate {
            query.append_pair("maxRate", &rate.to_string());
        }
        if let Some(bits) = self.limits.max_depth {
            query.append_pair("maxDepth", &bits.to_string());
        }
        if self.stereo {
            query.append_pair("stereo", "true");
        }
        if self.sonos {
            query.append_pair("sonos", "true");
        }
        if let Some(max) = self.limits.max_channels {
            query.append_pair("maxChannels", &max.to_string());
        }
        if self.wav_channels() > 2 || (self.wav_channels.is_some() && !self.sonos) {
            query.append_pair("wavChannels", &self.wav_channels().to_string());
        }
        if !self.accepts.is_empty() {
            query.append_pair("accepts", &self.accepts.join(","));
        }
        query.finish()
    }

    pub fn channel_limit(&self, mime: &str) -> u8 {
        if self.stereo || self.sonos || canonical(mime) == "audio/mpeg" {
            return 2;
        }
        let limit = self.limits.max_channels.unwrap_or(8);
        if canonical(mime) == "audio/wav" {
            self.wav_channels.unwrap_or(2).min(limit)
        } else {
            limit
        }
    }

    pub fn wav_channels(&self) -> u8 {
        if self.supports("audio/wav") {
            self.channel_limit("audio/wav")
        } else {
            2
        }
    }

    pub fn supports(&self, mime: &str) -> bool {
        self.accepts.is_empty()
            || self
                .accepts
                .iter()
                .any(|entry| entry == "audio/*" || canonical(entry) == canonical(mime))
    }

    /// Keep a strict renderer's preferred MIME alias consistent between DIDL
    /// and HTTP. Never put untrusted protocolInfo strings into either header.
    pub fn mime_for(&self, mime: &str) -> String {
        if self.accepts.iter().any(|s| s == mime) {
            return mime.to_owned();
        }
        for alias in [
            "audio/x-flac",
            "audio/x-wav",
            "audio/wave",
            "audio/x-aiff",
            "audio/mp3",
            "audio/x-m4a",
            "application/ogg",
        ] {
            if canonical(alias) == canonical(mime) && self.accepts.iter().any(|s| s == alias) {
                return alias.into();
            }
        }
        mime.to_owned()
    }

    /// Sonos accepts 24-bit lossless compression, but only 16-bit WAV/AIFF.
    pub fn max_depth_for(&self, mime: &str) -> Option<u8> {
        if self.sonos && matches!(canonical(mime), "audio/wav" | "audio/aiff") {
            Some(16)
        } else {
            self.limits.max_depth
        }
    }

    pub fn accepts_original(&self, mime: &str, audio: &AudioOutput) -> bool {
        self.supports(mime)
            && audio
                .sample_rate
                .zip(self.limits.max_rate)
                .is_none_or(|(r, m)| r <= m)
            && audio
                .bit_depth
                .zip(self.max_depth_for(mime))
                .is_none_or(|(b, m)| b <= m)
            && audio.channels.is_none_or(|c| c <= self.channel_limit(mime))
    }

    pub fn fallback(&self) -> Format {
        if self.limits.format != Format::Auto {
            return self.limits.format;
        }
        if self.supports("audio/flac") {
            Format::Flac
        } else if self.supports("audio/wav") {
            Format::Wav
        } else if self.supports("audio/mpeg") {
            Format::Mp3
        } else {
            Format::Original
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudioOutput {
    pub codec: String,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    pub converted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalization: Option<tonearm_core::loudness::AppliedGain>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Delivery {
    Ts,
    Mp2t,
    Mp4,
    HevcTs,
    HevcMp4,
}

impl Delivery {
    pub fn hevc(self) -> bool {
        matches!(self, Self::HevcTs | Self::HevcMp4)
    }
    pub fn mp4(self) -> bool {
        matches!(self, Self::Mp4 | Self::HevcMp4)
    }
    pub fn file(self) -> &'static str {
        if self.mp4() {
            "stream.mp4"
        } else {
            "stream.ts"
        }
    }
    pub fn mime(self) -> &'static str {
        if self.mp4() {
            "video/mp4"
        } else if self == Self::Mp2t {
            "video/mp2t"
        } else {
            "video/mpeg"
        }
    }
}

impl UpnpInfo {
    pub fn delivery(&self) -> Option<Delivery> {
        if self.is_sonos() {
            return None;
        }
        // The Xbox offers both, but stalls after a seek in a transport stream.
        let xbox = self.model.as_ref().is_some_and(|m| m.contains("Xbox"));
        if xbox && self.video.iter().any(|m| m == "video/mp4") {
            return Some(Delivery::Mp4);
        }
        if self
            .video
            .iter()
            .any(|m| matches!(m.as_str(), "video/mpeg" | "video/*"))
        {
            Some(Delivery::Ts)
        } else if self.video.iter().any(|m| m == "video/mp2t") {
            Some(Delivery::Mp2t)
        } else if self.video.iter().any(|m| m == "video/mp4") {
            Some(Delivery::Mp4)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_aliases_and_sonos_defaults() {
        let info = UpnpInfo {
            model: Some("IKEA SYMFONISK".into()),
            audio: vec!["audio/x-flac".into(), "audio/x-wav".into()],
            ..UpnpInfo::default()
        };
        let policy = info.policy(Limits::default());
        assert_eq!(policy.fallback(), Format::Flac);
        assert_eq!(policy.mime_for("audio/flac"), "audio/x-flac");
        assert_eq!(policy.mime_for("audio/wav"), "audio/x-wav");
        assert_eq!(policy.limits.max_rate, Some(48000));
        assert_eq!(policy.limits.max_depth, Some(24));
        assert_eq!(policy.max_depth_for("audio/x-flac"), Some(24));
        assert_eq!(policy.max_depth_for("audio/x-wav"), Some(16));
        assert_eq!(policy.max_depth_for("audio/aiff"), Some(16));
        assert!(policy.query().contains("sonos=true"));
        assert!(policy.stereo);
        let info = UpnpInfo {
            video: vec!["video/mp2t".into()],
            ..UpnpInfo::default()
        };
        assert_eq!(info.delivery().unwrap().mime(), "video/mp2t");
        let mut info = UpnpInfo {
            video: vec!["video/mpeg".into(), "video/mp4".into()],
            ..UpnpInfo::default()
        };
        assert_eq!(info.delivery(), Some(Delivery::Ts));
        info.model = Some("Xbox One".into());
        assert_eq!(info.delivery(), Some(Delivery::Mp4));
    }
}
