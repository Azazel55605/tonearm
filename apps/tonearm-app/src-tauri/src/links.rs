//! Opens the few outside pages the interface links to in the person's browser.
use tauri_plugin_opener::OpenerExt as _;

/// Where people make their own tokens, and the sources that ask us to link them.
const HOSTS: [&str; 5] = [
    "listenbrainz.org",
    "discord.com",
    "www.discogs.com",
    "open-meteo.com",
    "www.geonames.org",
];

fn allowed(url: &str) -> Option<url::Url> {
    let url = url::Url::parse(url).ok()?;
    let plain = url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none();
    // On GitHub only this project's releases.
    let release = url.as_str().starts_with(tonearm_client::release::RELEASES);
    let known = url.host_str().is_some_and(|h| HOSTS.contains(&h));
    (plain && (known || release)).then_some(url)
}

#[tauri::command]
pub(crate) fn open_link(app: tauri::AppHandle, url: &str) -> Result<(), String> {
    let url = allowed(url).ok_or("This link can't be opened.")?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| "Couldn't open your browser.".into())
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn only_known_https_pages_open() {
        for url in [
            "https://listenbrainz.org/settings/",
            "https://discord.com/developers/applications",
            "https://www.discogs.com/release/249504",
            "https://open-meteo.com/",
            "https://www.geonames.org/",
            "https://github.com/Azazel55605/tonearm/releases/tag/v0.2.0",
        ] {
            assert_eq!(allowed(url).unwrap().as_str(), url);
        }
        for url in [
            "http://listenbrainz.org/settings/",
            "https://listenbrainz.org.example.org/",
            "https://someone@discord.com/",
            "https://discord.com:8443/",
            "https://github.com/someone/else/releases/",
            "https://github.com/Azazel55605/tonearm/releases/../../../someone",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "",
        ] {
            assert!(allowed(url).is_none(), "{url}");
        }
    }
}
