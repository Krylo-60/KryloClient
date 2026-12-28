use std::path::PathBuf;

#[cfg(target_os = "windows")]
const VERSION_URL: &str = "https://kryloclient.krims-code.net/version";
#[cfg(target_os = "windows")]
const MIN_EXE_BYTES: u64 = 10_000_000;

#[cfg(target_os = "windows")]
fn sidecar_path(exe: &std::path::Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    exe.with_file_name(name)
}

/// Runs right at startup before opening the UI.
/// If a complete update was downloaded in the background on a previous session,
/// swaps `<exe>.new` into place, spawns the new binary, and returns `true` so
/// the caller exits immediately.
#[cfg(target_os = "windows")]
pub fn apply_pending_update() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let old_exe = sidecar_path(&exe, ".old");
    let new_exe = sidecar_path(&exe, ".new");
    let commit_file = sidecar_path(&exe, ".new.commit");
    let part_file = sidecar_path(&exe, ".new.part");

    // Clean up stale backup from a previous update.
    if old_exe.exists() {
        let _ = std::fs::remove_file(&old_exe);
    }

    let Ok(meta) = std::fs::metadata(&new_exe) else {
        return false;
    };
    if meta.len() < MIN_EXE_BYTES {
        let _ = std::fs::remove_file(&new_exe);
        let _ = std::fs::remove_file(&commit_file);
        return false;
    }

    // Rename running exe aside, move new exe into place, restore on failure.
    if std::fs::rename(&exe, &old_exe).is_err() {
        return false;
    }
    if std::fs::rename(&new_exe, &exe).is_err() {
        let _ = std::fs::rename(&old_exe, &exe);
        return false;
    }

    let _ = std::fs::remove_file(&commit_file);
    let _ = std::fs::remove_file(&part_file);

    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if std::process::Command::new(&exe).args(args).spawn().is_ok() {
        return true;
    }
    false
}

#[cfg(not(target_os = "windows"))]
pub fn apply_pending_update() -> bool {
    false
}

/// Checks `https://kryloclient.krims-code.net/version` in the background and
/// silently downloads a newer `.exe` to `<exe>.new` without blocking the user
/// from launching or playing Minecraft.
#[cfg(target_os = "windows")]
pub fn spawn_background_check() {
    let current_commit = option_env!("KRYLO_BUILD_COMMIT").unwrap_or("").trim();
    if current_commit.is_empty() {
        return;
    }

    tokio::spawn(async move {
        if let Err(err) = check_and_stage(current_commit).await {
            tracing::debug!("krylo auto-updater skipped: {err}");
        }
    });
}

#[cfg(not(target_os = "windows"))]
pub fn spawn_background_check() {}

#[cfg(target_os = "windows")]
async fn check_and_stage(current_commit: &str) -> Result<(), String> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let new_exe = sidecar_path(&exe, ".new");
    let part_exe = sidecar_path(&exe, ".new.part");
    let commit_file = sidecar_path(&exe, ".new.commit");

    let api_client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;

    let info: serde_json::Value = api_client
        .get(VERSION_URL)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let remote_commit = info
        .get("commit")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if remote_commit.is_empty() || remote_commit.eq_ignore_ascii_case(current_commit) {
        return Ok(());
    }

    // Already staged this exact commit.
    if new_exe.exists()
        && std::fs::metadata(&new_exe)
            .map(|m| m.len() >= MIN_EXE_BYTES)
            .unwrap_or(false)
        && std::fs::read_to_string(&commit_file)
            .map(|c| c.trim().eq_ignore_ascii_case(remote_commit))
            .unwrap_or(false)
    {
        return Ok(());
    }

    let dl_key = if cfg!(target_arch = "aarch64") {
        "windows_arm64"
    } else {
        "windows_x64"
    };
    let dl_url = info
        .get("downloads")
        .and_then(|d| d.get(dl_key))
        .and_then(|v| v.as_str())
        .or_else(|| info.get("download").and_then(|v| v.as_str()))
        .ok_or_else(|| "missing download url".to_string())?;

    let dl_client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = dl_client
        .get(dl_url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;

    let mut file = tokio::fs::File::create(&part_exe)
        .await
        .map_err(|e| e.to_string())?;
    let mut stream = resp.bytes_stream();
    let mut total: u64 = 0;

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| e.to_string())?;
        file.write_all(&bytes).await.map_err(|e| e.to_string())?;
        total += bytes.len() as u64;
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);

    if total < MIN_EXE_BYTES {
        let _ = std::fs::remove_file(&part_exe);
        return Err("downloaded file too small".to_string());
    }

    let _ = std::fs::remove_file(&new_exe);
    std::fs::rename(&part_exe, &new_exe).map_err(|e| e.to_string())?;
    let _ = std::fs::write(&commit_file, remote_commit);

    tracing::info!(
        commit = %remote_commit,
        bytes = total,
        "staged Krylo Client background update; will apply on next launch"
    );
    Ok(())
}
