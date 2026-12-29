//! Restoration is an offline operation, never a live database swap.
use super::{
    CONFIG_FILE, LIGHTS, Paths, Result, as_text, connect, directory, ensure, fs, hex, resource,
    stage_and_preview,
};
use anyhow::Context;
use sqlx::Connection;
use std::path::Path;

/// Preview a backup or restore the bytes matching a previously reviewed digest.
/// The binary holds its exclusive data directory lock during either operation.
///
/// # Errors
/// Invalid input, an incompatible snapshot, failed checks or a filesystem error.
pub async fn command(paths: &Paths, args: &[String]) -> Result<serde_json::Value> {
    let (id, confirm) = match args {
        [op, id] if op == "backup-preview" => (id, None),
        [op, id, hash] if op == "restore" => (id, Some(hash)),
        _ => {
            anyhow::bail!("Use backup-preview <snapshot> or restore <snapshot> <reviewed SHA-256>")
        }
    };
    let stage = tempfile::tempdir_in(&paths.config_dir)?;
    let (file, mut preview) = stage_and_preview(&directory(paths), id, stage.path()).await?;
    let Some(hash) = confirm else {
        return Ok(preview);
    };
    ensure!(
        preview["sha256"].as_str() == Some(hash.as_str()),
        "Preview the backup and supply its exact SHA-256"
    );
    let mut db = connect(&file, false).await?;
    for name in [CONFIG_FILE, LIGHTS] {
        let bytes = resource(&mut db, name).await?;
        fs::write(stage.path().join(name), bytes).await?;
    }
    let artwork = crate::artwork_store::ArtworkStore::new(&paths.cache_dir)?;
    let hashes: Vec<String> = sqlx::query_scalar("SELECT hash FROM artwork")
        .fetch_all(&mut db)
        .await?;
    for hash in hashes {
        ensure!(hex(&hash, 64), "Invalid cover identity");
        let bytes = resource(&mut db, &hash).await?;
        ensure!(
            crate::artwork_store::ArtworkStore::hash(&bytes) == hash,
            "Invalid artwork"
        );
        let target = artwork.original_path(&hash);
        if !fs::try_exists(&target).await? || super::file_hash(&target).await? != hash {
            let tmp = tempfile::NamedTempFile::new_in(paths.cache_dir.join("artwork"))?;
            fs::write(tmp.path(), bytes).await?;
            tmp.persist(target)?;
        }
    }
    sqlx::query("DROP TABLE backup_resources")
        .execute(&mut db)
        .await?;
    sqlx::query("VACUUM INTO ?")
        .bind(as_text(&stage.path().join("tonearm.db"))?)
        .execute(&mut db)
        .await?;
    db.close().await?;
    if fs::try_exists(&paths.database).await? {
        let mut current = connect(&paths.database, false).await?;
        let (busy, _, _): (i64, i64, i64) = sqlx::query_as("PRAGMA wal_checkpoint(TRUNCATE)")
            .fetch_one(&mut current)
            .await?;
        ensure!(busy == 0, "Stop all users of the database before restoring");
        current.close().await?;
    }
    for sidecar in ["tonearm.db-wal", "tonearm.db-shm", "tonearm.db-journal"] {
        ensure!(
            !fs::try_exists(paths.config_dir.join(sidecar)).await?,
            "A database sidecar is still present. Stop all servers before restoring"
        );
    }
    let previous = replace(&paths.config_dir, stage.path())?;
    preview["previousConfig"] = serde_json::json!(previous);
    preview["restored"] = true.into();
    Ok(preview)
}

fn replace(dir: &Path, stage: &Path) -> Result<std::path::PathBuf> {
    let before = tempfile::Builder::new()
        .prefix("before-restore-")
        .tempdir_in(dir)?;
    let names = [CONFIG_FILE, LIGHTS, "tonearm.db"];
    // Save the previous generation before the first replacement. All incoming
    // files and the rollback copy are on the config filesystem.
    for name in names {
        let path = dir.join(name);
        if path.try_exists()? {
            ensure!(
                path.symlink_metadata()?.is_file(),
                "Expected a regular {name}"
            );
            std::fs::copy(&path, before.path().join(name))?;
        }
        std::fs::File::open(stage.join(name))?.sync_all()?;
    }
    let previous = before.keep();
    for (i, name) in names.iter().enumerate() {
        if let Err(e) = std::fs::rename(stage.join(name), dir.join(name)) {
            for done in &names[..i] {
                let old = previous.join(done);
                if old.exists() {
                    std::fs::copy(old, dir.join(done))?;
                } else {
                    std::fs::remove_file(dir.join(done))?;
                }
            }
            return Err(e).context("Failed to publish the restored catalog");
        }
    }
    Ok(previous)
}
