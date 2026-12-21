use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tonearm_library::tags::{valid_fingerprint, valid_id};

use super::worker::Job;
use super::{Keys, RecordingCandidate};
use crate::enrichment::{http::Remote, same};
use crate::scanner::UNKNOWN_ARTIST;

#[derive(Debug)]
pub(in crate::enrichment) enum Failure {
    Keys,
    Retry(i64),
    Rejected,
    Tools,
    Audio,
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::NotFound {
            Self::Tools
        } else {
            Self::Audio
        }
    }
}

pub(super) enum Input {
    Id(String),
    Stored(String),
    Generated(String),
}

impl Input {
    pub fn source(&self) -> &'static str {
        match self {
            Self::Id(_) => "taggedId",
            Self::Stored(_) => "taggedFingerprint",
            Self::Generated(_) => "generated",
        }
    }

    pub async fn prepare(job: &Job) -> Result<Self, Failure> {
        if let Some(id) = &job.tagged_id {
            return Ok(Self::Id(id.clone()));
        }
        if let Some(fp) = &job.fingerprint {
            return Ok(Self::Stored(fp.clone()));
        }
        let fp = tokio::time::timeout(Duration::from_secs(45), fingerprint(job))
            .await
            .map_err(|_| Failure::Audio)??;
        Ok(Self::Generated(fp))
    }

    pub async fn lookup(
        &self,
        remote: &Remote,
        keys: &Keys,
        duration_ms: i64,
    ) -> Result<Vec<RecordingCandidate>, Failure> {
        let mut fields = vec![("meta", "recordings")];
        let seconds = ((duration_ms + 500) / 1000).max(1).to_string();
        let id = match self {
            Self::Id(value) => {
                fields.push(("trackid", value.as_str()));
                Some(value.as_str())
            }
            Self::Stored(fp) | Self::Generated(fp) => {
                fields.push(("duration", &seconds));
                fields.push(("fingerprint", fp.as_str()));
                None
            }
        };
        let response = remote
            .acoustid(&keys.app, keys.user.as_deref(), &fields)
            .await?;
        candidates(&response, id)
    }
}

// Decode only the selected CUE span and at most two minutes, even for long
// recordings. fpcalc receives local PCM, never a path or network URL.
async fn fingerprint(job: &Job) -> Result<String, Failure> {
    if job.duration_ms < 3000 {
        return Err(Failure::Audio);
    }
    let audio = Command::new("ffmpeg")
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-threads",
            "1",
            "-ss",
        ])
        .arg(format!("{}ms", job.start_ms))
        .arg("-i")
        .arg(&job.path)
        .arg("-t")
        .arg(format!("{}ms", job.duration_ms.min(120_000)))
        .args([
            "-map", "0:a:0", "-ac", "1", "-ar", "11025", "-f", "s16le", "pipe:1",
        ])
        .output()
        .await?;
    if !audio.status.success() || audio.stdout.is_empty() {
        return Err(Failure::Audio);
    }
    let mut child = Command::new("fpcalc")
        .kill_on_drop(true)
        .args([
            "-format",
            "s16le",
            "-rate",
            "11025",
            "-channels",
            "1",
            "-length",
            "120",
            "-plain",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or(Failure::Audio)?;
    let (output, write) = tokio::join!(child.wait_with_output(), async {
        let written = stdin.write_all(&audio.stdout).await;
        drop(stdin);
        written
    });
    let output = output?;
    write?;
    let value = std::str::from_utf8(&output.stdout)
        .map_err(|_| Failure::Audio)?
        .trim();
    // Some releases of fpcalc return 3 on EOF after printing a complete result.
    if !valid_fingerprint(value) || (!output.status.success() && output.status.code() != Some(3)) {
        return Err(Failure::Audio);
    }
    Ok(value.to_owned())
}

fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value[field]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 512)
}

fn candidates(response: &Value, tagged: Option<&str>) -> Result<Vec<RecordingCandidate>, Failure> {
    let mut found = BTreeMap::<String, RecordingCandidate>::new();
    for item in response["results"].as_array().ok_or(Failure::Retry(0))? {
        let Some(id) = text(item, "id").filter(|s| valid_id(s)) else {
            continue;
        };
        let score = item["score"]
            .as_f64()
            .filter(|v| (0.0..=1.0).contains(v))
            .unwrap_or_else(|| if tagged == Some(id) { 1.0 } else { 0.0 });
        for r in item["recordings"].as_array().into_iter().flatten() {
            let (Some(mbid), Some(title)) =
                (text(r, "id").filter(|s| valid_id(s)), text(r, "title"))
            else {
                continue;
            };
            let artist = r["artists"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| text(a, "name"))
                .take(16)
                .collect::<Vec<_>>()
                .join(", ");
            if artist.is_empty() {
                continue;
            }
            let key = mbid.to_ascii_lowercase();
            if found.get(&key).is_some_and(|c| c.score >= score) {
                continue;
            }
            found.insert(
                key.clone(),
                RecordingCandidate {
                    recording_id: key,
                    acoustid_id: id.to_ascii_lowercase(),
                    title: title.to_owned(),
                    artist,
                    duration: r["duration"].as_i64().filter(|v| *v > 0),
                    score,
                },
            );
        }
    }
    let mut candidates = found.into_values().collect::<Vec<_>>();
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    candidates.truncate(20);
    Ok(candidates)
}

pub(super) fn automatic<'a>(
    job: &Job,
    choices: &'a [RecordingCandidate],
) -> Option<&'a RecordingCandidate> {
    // An AcoustID cluster may describe several recordings, even at 100%.
    // A score alone cannot resolve those or a conflict with local tags.
    let [c] = choices else {
        return None;
    };
    let close = c
        .duration
        .is_some_and(|d| d.abs_diff(job.duration_ms / 1000) <= 3);
    (c.score >= 0.95
        && close
        && (job.missing_title || same(&job.title, &c.title))
        && (job.artist == UNKNOWN_ARTIST || same(&job.artist, &c.artist))
        && job
            .recording
            .as_ref()
            .is_none_or(|id| id.eq_ignore_ascii_case(&c.recording_id)))
    .then_some(c)
}
