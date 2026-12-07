use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::super::error::{UpdateError, UpdateErrorKind};
use super::super::http::download_and_verify;
use super::super::model::{STAGING_SEQ, StagedUpdate, UpdateManifest};
use super::helper::{resolve_helper, resolve_installed_helper};
use super::launch::{launch_helper, relaunch_args_from};

pub fn unique_staging_path(prefix: &str, version: &str) -> PathBuf {
    staging_path_in(&std::env::temp_dir(), prefix, version)
}

fn staging_path_in(dir: &Path, prefix: &str, version: &str) -> PathBuf {
    let seq = STAGING_SEQ.fetch_add(1, Ordering::SeqCst);
    dir.join(format!(
        "{prefix}_{version}_{}_{}_{}.exe",
        std::process::id(),
        unix_now(),
        seq
    ))
}

pub fn stage_helper(src: &Path) -> Result<PathBuf, UpdateError> {
    let dest = unique_staging_path("kcfix-updater", "helper");
    std::fs::copy(src, &dest)
        .map_err(|err| UpdateError::with_detail(UpdateErrorKind::HelperStage, err))?;
    Ok(dest)
}

const REPLACEMENT_PREFIX: &str = "KeyboardChatteringFix_update";

/// Whether the swap can work: the helper renames the app inside its own
/// folder with this process's rights. Asked before downloading, because the
/// helper only runs after the app has exited.
pub fn install_dir_writable(current_exe: &Path) -> bool {
    let Some(dir) = current_exe.parent() else {
        return false;
    };
    let probe = staging_path_in(dir, REPLACEMENT_PREFIX, "probe");
    let created = std::fs::File::create_new(&probe).is_ok();
    if created {
        let _ = std::fs::remove_file(&probe);
    }
    created
}

/// Which helper runs and where the download goes.
pub(super) struct StagingLayout {
    pub(super) helper: PathBuf,
    pub(super) helper_is_copy: bool,
    pub(super) replacement: PathBuf,
}

/// A normal instance runs a copy of the helper from %TEMP% and downloads
/// there, so it needs nothing in the install folder before the swap.
///
/// An administrator instance must not run or install anything from %TEMP%,
/// which every program of the account can write (2026-10-22 audit
/// ISSUE-003). It runs the installed helper and downloads beside the app:
/// whoever can write there can already replace the app itself.
pub(super) fn staging_layout(
    current_exe: &Path,
    version: &str,
    elevated: bool,
) -> Result<StagingLayout, UpdateError> {
    if elevated {
        let helper = resolve_installed_helper(current_exe)?;
        let dir = current_exe.parent().unwrap_or_else(|| Path::new("."));
        return Ok(StagingLayout {
            helper,
            helper_is_copy: false,
            replacement: staging_path_in(dir, REPLACEMENT_PREFIX, version),
        });
    }
    let helper_src = resolve_helper(current_exe)?;
    Ok(StagingLayout {
        helper: stage_helper(&helper_src)?,
        helper_is_copy: true,
        replacement: unique_staging_path(REPLACEMENT_PREFIX, version),
    })
}

pub fn prepare_update(
    manifest: &UpdateManifest,
    elevated: bool,
) -> Result<StagedUpdate, UpdateError> {
    let current_exe = std::env::current_exe()
        .map_err(|e| UpdateError::with_detail(UpdateErrorKind::ExePath, e))?;
    let layout = staging_layout(&current_exe, &manifest.version, elevated)?;
    let staged = StagedUpdate {
        helper: layout.helper,
        helper_is_copy: layout.helper_is_copy,
        current_exe,
        replacement: layout.replacement,
        sha256: manifest.sha256.clone(),
        relaunch_args: relaunch_args_from(std::env::args().skip(1)),
    };
    if let Err(err) = download_and_verify(manifest, &staged.replacement) {
        discard_staged(&staged);
        return Err(err);
    }
    Ok(staged)
}

/// Delete staged files when the update could not start, so repeated
/// failures do not accumulate executables.
pub fn discard_staged(staged: &StagedUpdate) {
    if staged.helper_is_copy
        && let Err(err) = std::fs::remove_file(&staged.helper)
    {
        tracing::warn!(%err, "could not discard staged helper");
    }
    // A failed download may have removed it already.
    if let Err(err) = std::fs::remove_file(&staged.replacement)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%err, "could not discard staged replacement");
    }
}

/// File names `unique_staging_path` produces for the helper copy and the
/// downloaded replacement.
pub(super) fn is_staging_file_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".exe")
        && (lower.starts_with("kcfix-updater_helper_")
            || lower.starts_with("keyboardchatteringfix_update_"))
}

/// Staging files younger than this are never deleted: no update step holds
/// one longer than a few minutes (helper wait 120 s + readiness 60 s), so a
/// younger file may belong to an update that is still in flight — e.g. after
/// the user relaunched the app while the helper waited (ISSUE-004).
const STAGING_MAX_AGE: Duration = Duration::from_secs(60 * 60);

/// Remove staging leftovers in %TEMP% and beside the app (where an
/// administrator update downloads): the helper copy always survives a
/// successful update (a running helper cannot delete itself), and a crash can
/// strand a replacement (G4). Runs once at startup, after the single-instance
/// guard. Only files older than [`STAGING_MAX_AGE`] go: a younger file may
/// belong to an update that is still in flight. A helper that is still
/// running keeps its image locked and is simply skipped.
pub fn cleanup_stale_staging() {
    cleanup_staging_dir(&std::env::temp_dir(), STAGING_MAX_AGE);
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        cleanup_staging_dir(dir, STAGING_MAX_AGE);
    }
}

pub(super) fn cleanup_staging_dir(dir: &Path, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let path = entry.path();
        if !is_staging_file_name(&name.to_string_lossy()) || !path.is_file() {
            continue;
        }
        // A missing mtime or a fresh file may be an update still in flight:
        // keep it.
        let stale = path
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age >= max_age);
        if stale && let Err(err) = std::fs::remove_file(&path) {
            tracing::debug!(%err, file = ?name, "staging leftover still in use");
        }
    }
}

// One-shot convenience wrapper (prepare + launch). The tray flow uses the
// two steps separately so staged files can be discarded on launch failure.
#[allow(dead_code)]
pub fn apply_update(
    manifest: &UpdateManifest,
    lang: crate::i18n::Language,
) -> Result<(), UpdateError> {
    let staged = prepare_update(manifest, crate::ui::self_elevated())?;
    launch_helper(&staged, lang)
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
