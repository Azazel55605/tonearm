//! Hyprland doesn't expose a layer's effective blur in `layers`. Read the config
//! files the way Hyprland loads them (newer versions no longer include the config
//! in `systeminfo`). Only an explicit Tonearm rule opts in, and the configuration
//! is never executed.
use std::collections::HashSet;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::WebviewWindow;

// Repeated tray clicks need a single read of the compositor's configuration.
static LAST_QUERY: Mutex<Option<Instant>> = Mutex::new(None);

fn query(socket: &Path, command: &[u8]) -> Option<String> {
    let mut stream = UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    stream.write_all(command).ok()?;
    let mut result = String::new();
    stream
        .take(4 * 1024 * 1024)
        .read_to_string(&mut result)
        .ok()?;
    Some(result)
}

fn mini_namespace(value: &str) -> bool {
    matches!(
        value,
        "tonearm-mini" | "^tonearm-mini$" | "^(tonearm-mini)$"
    )
}

fn legacy_rule(line: &str) -> Option<bool> {
    let rule = line
        .strip_prefix("layerrule")?
        .trim_start()
        .strip_prefix('=')?;
    let (a, b) = rule.split_once(',')?;
    let (effect, target) = if a.trim().starts_with("match:namespace ") {
        (b, a)
    } else {
        (a, b)
    };
    let target = target.trim();
    if !mini_namespace(target.strip_prefix("match:namespace ").unwrap_or(target)) {
        return None;
    }
    match effect.trim() {
        "blur" | "blur on" | "blur 1" | "blur true" => Some(true),
        "blur off" | "blur 0" | "blur false" | "unset" => Some(false),
        _ => None,
    }
}

// Recognise a literal namespace and boolean in Hyprland's Lua configuration.
// Never execute the configuration or infer a verdict from computed Lua values.
fn lua_rule(body: &str) -> Option<bool> {
    let mut target = false;
    let mut blur = None;
    let body = body.replace(",}", "}");
    for field in body.split(',').filter(|s| !s.is_empty()) {
        let (key, value) = field.split_once('=')?;
        match key {
            "match" => {
                let namespace = value.strip_prefix("{namespace=")?.strip_suffix('}')?;
                let quote = namespace
                    .chars()
                    .next()
                    .filter(|c| matches!(c, '\'' | '"'))?;
                target = mini_namespace(namespace.strip_prefix(quote)?.strip_suffix(quote)?);
            }
            "blur" => blur = value.parse::<bool>().ok(),
            "enabled" if value != "true" => return None,
            _ => {}
        }
    }
    target.then_some(blur).flatten()
}

fn explicit_blur(config: &str) -> bool {
    let mut blur = false;
    let mut lua = String::new();
    let mut block_comment = false;
    for line in config.lines() {
        if block_comment || line.trim_start().starts_with("--[[") {
            block_comment = !line.contains("]]");
            continue;
        }
        let line = line.split('#').next().unwrap_or_default();
        let line = line.split("--").next().unwrap_or_default().trim();
        if line.starts_with("hl.layer_rule(") || !lua.is_empty() {
            lua.extend(line.split_whitespace());
            if let Some(body) = lua.strip_suffix("})") {
                if let Some(value) = body.strip_prefix("hl.layer_rule({").and_then(lua_rule) {
                    blur = value;
                }
                lua.clear();
            }
        } else if let Some(value) = legacy_rule(line) {
            blur = value;
        }
    }
    blur
}

const MAX_CONFIG: usize = 4 * 1024 * 1024;
const MAX_DEPTH: usize = 16;

/// The first quoted string after `call`, e.g. `settings.misc` in `require("settings.misc")`.
fn quoted_after<'a>(line: &'a str, call: &str) -> Option<&'a str> {
    let rest = line[line.find(call)? + call.len()..].trim_start();
    let rest = rest.strip_prefix('(').unwrap_or(rest).trim_start();
    let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let rest = &rest[1..];
    Some(&rest[..rest.find(quote)?])
}

fn expand(path: &str, base: &Path) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME")
            .map_or_else(|| base.join(path), |h| PathBuf::from(h).join(rest)),
        None => base.join(path),
    }
}

/// A file this line loads: `require`/`dofile` in Lua, `source =` in hyprlang.
fn included(line: &str, lua: bool, root: &Path, dir: &Path) -> Option<PathBuf> {
    if lua {
        if let Some(module) = quoted_after(line, "require") {
            let path = root.join(module.replace('.', "/"));
            let file = path.with_extension("lua");
            return Some(if file.is_file() {
                file
            } else {
                path.join("init.lua")
            });
        }
        return quoted_after(line, "dofile").map(|p| expand(p, root));
    }
    let value = line
        .strip_prefix("source")?
        .trim_start()
        .strip_prefix('=')?
        .trim();
    Some(expand(value, dir))
}

fn include(root: &Path, file: &Path, depth: usize, seen: &mut HashSet<PathBuf>, out: &mut String) {
    let key = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    if depth > MAX_DEPTH || out.len() > MAX_CONFIG || !seen.insert(key) {
        return;
    }
    let Ok(text) = std::fs::read_to_string(file) else {
        return;
    };
    let lua = file.extension().is_some_and(|e| e == "lua");
    let dir = file.parent().unwrap_or(root);
    let mut block_comment = false;
    for line in text.lines() {
        out.push_str(line);
        out.push('\n');
        if block_comment || line.trim_start().starts_with("--[[") {
            block_comment = !line.contains("]]");
            continue;
        }
        let line = line.split('#').next().unwrap_or_default();
        let line = if lua {
            line.split("--").next().unwrap_or_default()
        } else {
            line
        };
        if let Some(next) = included(line.trim(), lua, root, dir) {
            include(root, &next, depth + 1, seen, out);
        }
    }
}

/// The text of the config in `root` and every file it loads, in load order.
fn config_text(root: &Path) -> Option<String> {
    let entry = ["hyprland.lua", "hyprland.conf"]
        .iter()
        .map(|name| root.join(name))
        .find(|p| p.is_file())?;
    let mut out = String::new();
    include(root, &entry, 0, &mut HashSet::new(), &mut out);
    Some(out)
}

fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|p| p.join("hypr"))
}

pub(super) fn refresh_backdrop(mini: &WebviewWindow) {
    let (Some(runtime), Some(instance)) = (
        std::env::var_os("XDG_RUNTIME_DIR"),
        std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE"),
    ) else {
        return;
    };
    {
        let mut last = LAST_QUERY
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if last.is_some_and(|time| time.elapsed() < Duration::from_secs(5)) {
            return;
        }
        *last = Some(Instant::now());
    }
    let socket = PathBuf::from(runtime)
        .join("hypr")
        .join(instance)
        .join(".socket.sock");
    let mini = mini.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let enabled = query(&socket, b"j/getoption decoration:blur:enabled")
            .and_then(|v| serde_json::from_str::<serde_json::Value>(&v).ok())
            .is_some_and(|v| v["int"] == 1 || v["bool"] == true);
        // Older Hyprland versions include the config in `systeminfo`.
        let blur = enabled
            && config_dir()
                .and_then(|dir| config_text(&dir))
                .or_else(|| query(&socket, b"c/systeminfo"))
                .is_some_and(|v| explicit_blur(&v));
        super::backdrop(&mini, blur);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_an_explicit_rule_for_this_surface() {
        assert!(!explicit_blur(
            "# layerrule = blur, tonearm-mini\nlayerrule = blur, waybar"
        ));
        assert!(explicit_blur(
            "layerrule = blur, tonearm-mini\nlayerrule = ignorezero, tonearm-mini"
        ));
        assert!(explicit_blur(
            "layerrule = blur on, match:namespace ^(tonearm-mini)$"
        ));
        assert!(!explicit_blur(
            "layerrule = blur, tonearm-mini\nlayerrule = blur off, match:namespace tonearm-mini"
        ));
        let lua = r#"hl.layer_rule({
            match = { namespace = "^(tonearm-mini)$" },
            blur = true,
        })"#;
        assert!(explicit_blur(lua));
        assert!(explicit_blur(&lua.replace(")$\" }", ")$\", }")));
        assert!(!explicit_blur(&format!("--[[\n{lua}\n]]")));
        assert!(!explicit_blur(&lua.replace("true", "false")));
        assert!(!explicit_blur(
            &lua.replace("blur = true", "enabled = false, blur = true")
        ));
        assert!(!explicit_blur(
            &lua.replace("tonearm-mini", "some-other-layer")
        ));
    }

    #[test]
    fn follows_the_files_the_config_loads() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("settings")).unwrap();
        std::fs::write(
            root.join("hyprland.lua"),
            "require(\"settings.misc\")\n-- require(\"settings.off\")\nrequire 'settings.layerrules'\n",
        )
        .unwrap();
        std::fs::write(
            root.join("settings/misc.lua"),
            "require(\"settings.misc\")\n",
        )
        .unwrap();
        std::fs::write(
            root.join("settings/layerrules.lua"),
            "hl.layer_rule({\n  match = { namespace = \"tonearm-mini\" },\n  blur = true,\n  ignore_alpha = 0.30,\n})\n",
        )
        .unwrap();
        std::fs::write(
            root.join("settings/off.lua"),
            "hl.layer_rule({ match = { namespace = \"tonearm-mini\" }, blur = false })\n",
        )
        .unwrap();
        // An unused file next to the config doesn't count.
        std::fs::write(
            root.join("old.lua"),
            "hl.layer_rule({ match = { namespace = \"tonearm-mini\" }, blur = false })",
        )
        .unwrap();
        assert!(explicit_blur(&config_text(root).unwrap()));

        let conf = tempfile::tempdir().unwrap();
        std::fs::write(conf.path().join("hyprland.conf"), "source = ./rules.conf\n").unwrap();
        std::fs::write(
            conf.path().join("rules.conf"),
            "layerrule = blur, tonearm-mini\n",
        )
        .unwrap();
        assert!(explicit_blur(&config_text(conf.path()).unwrap()));

        assert!(config_text(&root.join("missing")).is_none());
    }
}
