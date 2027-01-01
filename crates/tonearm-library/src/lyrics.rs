//! Parsing embedded and sidecar lyrics.

/// Prefer the historical lowercase and uppercase filenames when more than
/// one sidecar exists. Keep lookup bounded even in very large music folders.
pub const SIDECAR_EXTENSIONS: [&str; 8] = ["lrc", "LRC", "Lrc", "lRc", "lrC", "LRc", "LrC", "lRC"];

/// Splits LRC text into timed lines. Lines with several timestamps appear
/// once per timestamp; tags like `[ar:…]` are skipped. Text without any
/// timestamps comes back as untimed lines.
#[must_use]
pub fn parse(text: &str) -> Vec<(Option<u64>, String)> {
    fn stamp(tag: &str) -> Option<u64> {
        let (m, rest) = tag.split_once(':')?;
        let m: u64 = m.trim().parse().ok()?;
        let (sec, frac) = rest.split_once(['.', ':']).unwrap_or((rest, "0"));
        let sec: u64 = sec.trim().parse().ok()?;
        let digits: String = frac.chars().take(3).collect();
        let frac_ms = match digits.len() {
            0 => 0,
            1 => digits.parse::<u64>().ok()? * 100,
            2 => digits.parse::<u64>().ok()? * 10,
            _ => digits.parse::<u64>().ok()?,
        };
        m.checked_mul(60_000)?
            .checked_add(sec.checked_mul(1000)?)?
            .checked_add(frac_ms)
    }
    let mut timed = Vec::new();
    let mut plain = Vec::new();
    for raw in text.lines() {
        let mut line = raw.trim();
        let mut stamps = Vec::new();
        let mut tag_only = false;
        while let Some(rest) = line.strip_prefix('[') {
            let Some((tag, after)) = rest.split_once(']') else {
                break;
            };
            match stamp(tag) {
                Some(t) => stamps.push(t),
                None => tag_only = true,
            }
            line = after.trim_start();
        }
        if stamps.is_empty() {
            if !tag_only && !line.is_empty() {
                plain.push(line.to_owned());
            }
            continue;
        }
        for t in stamps {
            timed.push((Some(t), line.to_owned()));
        }
    }
    if timed.is_empty() {
        return plain.into_iter().map(|text| (None, text)).collect();
    }
    timed.sort_by_key(|l| l.0);
    timed
}
