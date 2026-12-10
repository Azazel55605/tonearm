//! Which tracks a receiver can pull as their original file. Both casting hosts use
//! the same decision when issuing a media URL and when serving its byte ranges.
use std::path::Path;

pub fn needs_conversion(
    path: &Path,
    codec: &str,
    rate: Option<i64>,
    channels: Option<i64>,
    cut: bool,
    chromecast: bool,
) -> bool {
    cut || chromecast
        && (rate.is_some_and(|r| r > 96_000)
            || channels.is_some_and(|n| n > 2)
            || matches!(
                codec.to_ascii_lowercase().as_str(),
                "alac" | "dsd" | "ape" | "wavpack"
            )
            || matches!(
                ext(path).as_deref(),
                Some("aiff" | "aif" | "caf" | "dsf" | "dff" | "ape" | "wv")
            ))
}
fn ext(path: &Path) -> Option<String> {
    path.extension()?.to_str().map(str::to_ascii_lowercase)
}
pub fn original_mime(path: &Path) -> String {
    match ext(path).as_deref() {
        Some("m4a" | "mp4") => "audio/mp4".into(),
        Some("opus" | "ogg" | "oga") => "audio/ogg".into(),
        Some("wav" | "wave") => "audio/wav".into(),
        Some("flac") => "audio/flac".into(),
        _ => mime_guess::from_path(path)
            .first_or_octet_stream()
            .to_string(),
    }
}
