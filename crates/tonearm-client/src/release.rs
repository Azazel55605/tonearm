//! Looks up the newest published version. Nothing about the person, their
//! server or their library is part of the request.
use crate::{ClientError, Result, agent, network};

/// Where people download a version and read what changed.
pub const RELEASES: &str = "https://github.com/Azazel55605/tonearm/releases/";

/// A version such as `0.2.0`, with an optional leading `v`. Test versions
/// such as `0.2.0-beta.1` count as the version they lead up to.
#[must_use]
pub fn parse(version: &str) -> Option<[u32; 3]> {
    let plain = version.trim().trim_start_matches('v');
    let plain = plain.split(['-', '+']).next()?;
    let mut parts = plain.split('.').map(|n| n.parse().ok());
    let found = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(found)
}

/// The version a "latest release" address leads to. Only stable releases of
/// this project count.
fn from_location(location: &str) -> Option<String> {
    let tag = location.strip_prefix(RELEASES)?.strip_prefix("tag/v")?;
    let [a, b, c] = parse(tag)?;
    let version = format!("{a}.{b}.{c}");
    (version == tag).then_some(version)
}

/// Asks GitHub which release is the newest. The answer is a redirect, which
/// is read and not followed.
///
/// # Errors
/// Fails if GitHub can't be reached or answers with something else.
pub fn latest() -> Result<String> {
    let response = agent(true)
        .get(format!("{RELEASES}latest"))
        .config()
        .max_redirects(0)
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        // A plain name. No version, system or account.
        .user_agent("Tonearm")
        .build()
        .call()
        .map_err(|e| network(&e))?;
    response
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .and_then(from_location)
        .ok_or_else(|| ClientError::Decode("no release was found".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number_and_ignore_suffixes() {
        assert_eq!(parse("v0.10.2"), Some([0, 10, 2]));
        assert_eq!(parse("0.2.0-beta.1"), Some([0, 2, 0]));
        assert!(parse("0.10.0") > parse("0.9.9"));
        for odd in ["", "1", "1.2", "1.2.3.4", "1.x.3", "latest"] {
            assert_eq!(parse(odd), None, "{odd}");
        }
    }

    #[test]
    fn only_a_stable_release_of_this_project_counts() {
        let at = |rest: &str| from_location(&format!("{RELEASES}{rest}"));
        assert_eq!(at("tag/v0.2.0").as_deref(), Some("0.2.0"));
        for rest in [
            "tag/v0.2.0-beta.1",
            "tag/nightly",
            "tag/v0.2.0/x",
            "",
            "latest",
        ] {
            assert_eq!(at(rest), None, "{rest}");
        }
        assert_eq!(
            from_location("https://example.org/releases/tag/v9.0.0"),
            None
        );
    }

    #[test]
    #[ignore = "asks GitHub for the newest release"]
    fn github_answers_with_a_version() {
        assert!(parse(&latest().unwrap()).is_some());
    }
}
