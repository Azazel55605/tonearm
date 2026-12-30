//! Export the exact preview. No device file paths or card credentials come from JS.
use serde_json::Value;

#[cfg(any(test, target_os = "android"))]
pub(crate) mod scanner;

#[cfg(target_os = "android")]
fn action(value: &Value) -> Result<Value, String> {
    let reply = crate::android::music_card(&value.to_string())?;
    if let Some(message) = reply["error"].as_str() {
        return Err(message.to_owned());
    }
    Ok(reply)
}

#[cfg(target_os = "android")]
#[tauri::command]
pub(super) async fn android_music_card(
    app: tauri::AppHandle,
    request: Value,
) -> Result<Value, String> {
    crate::blocking(app, move |_| match request["type"].as_str() {
        Some("take" | "scan" | "write" | "cancel" | "status") => action(&request),
        _ => Err("Unknown music card action.".into()),
    })
    .await
}

/// Keep the document inert even if the configured server returned unexpected HTML.
fn document(html: &str) -> Result<String, String> {
    let body = html
        .strip_prefix("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\">")
        .filter(|_| html.len() < 18_000_000)
        .ok_or("Invalid music card document.")?;
    Ok(format!(
        r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; font-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">{body}"#
    ))
}

#[tauri::command]
pub(super) async fn music_card_export(
    app: tauri::AppHandle,
    preview: Value,
) -> Result<Option<String>, String> {
    #[cfg(target_os = "android")]
    return crate::blocking(app, move |_|{
        let html=document(preview["html"].as_str().unwrap_or_default())?;
        action(&serde_json::json!({"type":"print","html":html,"width":preview["pageWidthMm"],"height":preview["pageHeightMm"]}))?;
        Ok(None)
    }).await;
    #[cfg(not(target_os = "android"))]
    {
        use tauri::Manager;
        let dir = app.path().download_dir().map_err(|e| e.to_string())?;
        tauri::async_runtime::spawn_blocking(move || {
            let html = document(preview["html"].as_str().unwrap_or_default())?;
            save(&dir, &html)
                .map(|p| Some(p.display().to_string()))
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

#[cfg(any(test, not(target_os = "android")))]
fn save(dir: &std::path::Path, html: &str) -> std::io::Result<std::path::PathBuf> {
    use std::io::Write;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(html.as_bytes())?;
    for n in 1..=999 {
        let path = dir.join(if n == 1 {
            "Tonearm music cards.html".into()
        } else {
            format!("Tonearm music cards ({n}).html")
        });
        match file.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(err) if err.error.kind() == std::io::ErrorKind::AlreadyExists => file = err.file,
            Err(err) => return Err(err.error),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn export_never_replaces_a_previous_sheet() {
        let dir = tempfile::tempdir().unwrap();
        let a = super::save(dir.path(), "first").unwrap();
        let b = super::save(dir.path(), "second").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read_to_string(a).unwrap(), "first");
        assert!(super::document("<html>").is_err());
    }
}
