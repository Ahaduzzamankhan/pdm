//! Install handoff: never overwrite running exe in place. Setups launch
//! then quit; bare exes swap via backup, restoring on failure.

use std::path::{Path, PathBuf};

use super::{Result, StagedUpdate, UpdateError};

/// Free-space guard run before downloading an update.
pub fn check_disk_space(dir: &Path, needed_bytes: u64) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let free = fs2::free_space(dir).map_err(UpdateError::Io)?;
    if free < needed_bytes {
        return Err(UpdateError::DiskSpace {
            needed: needed_bytes,
            free,
        });
    }
    Ok(())
}

/// Install verified staged update, launch new version; caller (view)
/// quits old process on Ok.
pub fn install(staged: &StagedUpdate) -> Result<()> {
    if staged.path.is_dir() {
        return install_delta(staged);
    }
    #[cfg(windows)]
    {
        install_windows(staged)
    }
    #[cfg(not(windows))]
    {
        install_unix(staged)
    }
}

/// Console-free spawn builder (Windows: CREATE_NO_WINDOW; unix: plain).
#[allow(unused_mut)]
fn delta_spawn_command(program: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Spawn a copy of this app in `--apply-delta` helper mode.
fn spawn_delta_helper(exe: &Path, staged: &StagedUpdate, install_dir: &Path) -> Result<()> {
    let staging = super::staging_dir();
    std::fs::create_dir_all(&staging)?;
    #[cfg(windows)]
    let helper_name = "pdm-update-helper.exe";
    #[cfg(not(windows))]
    let helper_name = "pdm-update-helper";
    let helper = staging.join(helper_name);
    std::fs::copy(exe, &helper)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755));
    }
    let mut cmd = delta_spawn_command(&helper.to_string_lossy());
    cmd.arg("--apply-delta")
        .arg("--delta-dir")
        .arg(&staged.path)
        .arg("--install-dir")
        .arg(install_dir)
        .arg("--pid")
        .arg(std::process::id().to_string());
    cmd.spawn().map_err(UpdateError::Io)?;
    Ok(())
}

/// Hand off to the in-app helper (or pdm-cli fallback) after this process exits.
fn install_delta(staged: &StagedUpdate) -> Result<()> {
    let exe = std::env::current_exe().map_err(UpdateError::Io)?;
    let Some(exe_dir) = exe.parent() else {
        return Err(UpdateError::Install(
            "executable has no parent directory".to_string(),
        ));
    };
    let install_dir = super::delta::install_dir_for_delta(&exe);
    if let Err(err) = spawn_delta_helper(&exe, staged, &install_dir) {
        tracing::warn!(error = %err, "in-app delta helper failed; trying pdm-cli");
        #[cfg(windows)]
        let cli_name = "pdm-cli.exe";
        #[cfg(not(windows))]
        let cli_name = "pdm-cli";
        let cli = exe_dir.join(cli_name);
        if !cli.is_file() {
            return Err(UpdateError::Install(
                "delta applier not found beside app".to_string(),
            ));
        }
        let mut cmd = delta_spawn_command(&cli.to_string_lossy());
        cmd.arg("update-apply")
            .arg("--delta-dir")
            .arg(&staged.path)
            .arg("--install-dir")
            .arg(&install_dir)
            .arg("--pid")
            .arg(std::process::id().to_string());
        cmd.spawn().map_err(UpdateError::Io)?;
    }
    Ok(())
}

/// Exe-swap primitive: stage beside exe, current→backup, staged→place;
/// restore backup if second move fails. Returns backup path.
pub fn replace_executable(staged: &Path, exe: &Path, backup: &Path) -> Result<PathBuf> {
    let dir = exe
        .parent()
        .ok_or_else(|| UpdateError::Install("executable has no parent directory".to_string()))?;
    let temp = dir.join(format!(".pdm-new-{}", std::process::id()));
    std::fs::copy(staged, &temp).map_err(UpdateError::Io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o755));
    }
    if backup.exists() {
        let _ = std::fs::remove_file(backup);
    }
    if let Err(err) = std::fs::rename(exe, backup) {
        let _ = std::fs::remove_file(&temp);
        return Err(UpdateError::Install(format!(
            "could not move current executable aside: {err}"
        )));
    }
    if let Err(err) = std::fs::rename(&temp, exe) {
        // Roll back so the installation is never left without a binary.
        let _ = std::fs::rename(backup, exe);
        let _ = std::fs::remove_file(&temp);
        return Err(UpdateError::Install(format!(
            "could not install new executable (previous version restored): {err}"
        )));
    }
    Ok(backup.to_path_buf())
}

fn spawn_executable(exe: &Path) -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::Command::new(exe)
        .args(&args)
        .spawn()
        .map(|_| ())
        .map_err(UpdateError::Io)
}

#[cfg(windows)]
fn install_windows(staged: &StagedUpdate) -> Result<()> {
    let lower = staged.asset_name.to_ascii_lowercase();
    if lower.ends_with("-setup.exe") {
        // Custom PDM setup (embedded payload wizard): it overwrites program
        // files in place, backing up the previous binaries first.
        std::process::Command::new(&staged.path)
            .spawn()
            .map_err(UpdateError::Io)?;
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(UpdateError::Io)?;
    let dir = exe
        .parent()
        .ok_or_else(|| UpdateError::Install("executable has no parent directory".to_string()))?;
    let backup = dir.join(format!("pdm-old-{}.exe", std::process::id()));
    replace_executable(&staged.path, &exe, &backup)?;
    match spawn_executable(&exe) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = std::fs::copy(&backup, &exe);
            Err(err)
        }
    }
}

#[cfg(not(windows))]
fn install_unix(staged: &StagedUpdate) -> Result<()> {
    let lower = staged.asset_name.to_ascii_lowercase();
    if lower.ends_with(".deb") {
        return install_deb(staged);
    }
    if lower.ends_with(".dmg") {
        return install_dmg(staged);
    }
    if lower.ends_with(".pkg") {
        return Err(UpdateError::Install(
            "this asset type needs manual installation; download it from the releases page"
                .to_string(),
        ));
    }
    let exe = std::env::current_exe().map_err(UpdateError::Io)?;
    let file_name = exe
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "pdm".to_string());
    let backup = exe.with_file_name(format!("{file_name}.bak-{}", staged.version));
    replace_executable(&staged.path, &exe, &backup)?;
    match spawn_executable(&exe) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = std::fs::copy(&backup, &exe);
            Err(err)
        }
    }
}

#[cfg(target_os = "linux")]
fn install_deb(staged: &StagedUpdate) -> Result<()> {
    let status = std::process::Command::new("pkexec")
        .args(["dpkg", "-i"])
        .arg(&staged.path)
        .status();
    match status {
        Ok(status) if status.success() => spawn_executable(Path::new("/usr/bin/pdm")),
        Ok(_) => Err(UpdateError::Install(
            "dpkg failed; install manually with: sudo dpkg -i <file>".to_string(),
        )),
        Err(err) => Err(UpdateError::Install(format!(
            "could not run pkexec ({err}); install manually with: sudo dpkg -i {}",
            staged.path.display()
        ))),
    }
}

#[cfg(all(not(windows), not(target_os = "linux")))]
fn install_deb(staged: &StagedUpdate) -> Result<()> {
    Err(UpdateError::Install(format!(
        "install the .deb manually: sudo dpkg -i {}",
        staged.path.display()
    )))
}

#[cfg(target_os = "macos")]
fn install_dmg(staged: &StagedUpdate) -> Result<()> {
    let mount = mount_dmg(&staged.path)?;
    let result = install_mounted_app(&mount);
    let _ = std::process::Command::new("hdiutil")
        .args(["detach"])
        .arg(&mount)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    result
}

#[cfg(target_os = "macos")]
fn mount_dmg(path: &Path) -> Result<PathBuf> {
    let output = std::process::Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-plist"])
        .arg(path)
        .output()
        .map_err(UpdateError::Io)?;
    if !output.status.success() {
        return Err(UpdateError::Install(
            "could not mount the disk image".to_string(),
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(inner) = trimmed
            .strip_prefix("<string>")
            .and_then(|value| value.strip_suffix("</string>"))
            && inner.starts_with("/Volumes/")
            && Path::new(inner).exists()
        {
            return Ok(PathBuf::from(inner));
        }
    }
    Err(UpdateError::Install(
        "could not find the mounted volume".to_string(),
    ))
}

#[cfg(target_os = "macos")]
fn install_mounted_app(mount: &Path) -> Result<()> {
    let app_src = std::fs::read_dir(mount)
        .map_err(UpdateError::Io)?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "app") && path.is_dir())
        .ok_or_else(|| UpdateError::Install("no .app bundle found in disk image".to_string()))?;
    let app_name = app_src
        .file_name()
        .ok_or_else(|| UpdateError::Install("invalid app bundle name".to_string()))?;
    let dest = Path::new("/Applications").join(app_name);
    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(UpdateError::Io)?;
    }
    copy_dir_all(&app_src, &dest)?;
    spawn_executable(&dest.join("Contents/MacOS/pdm"))
}

#[cfg(target_os = "macos")]
fn copy_dir_all(src: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(src).map_err(UpdateError::Io)? {
        let entry = entry.map_err(UpdateError::Io)?;
        let target = dest.join(entry.file_name());
        let file_type = entry.file_type().map_err(UpdateError::Io)?;
        if file_type.is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target).map_err(UpdateError::Io)?;
        }
        #[cfg(unix)]
        {
            if let Ok(metadata) = entry.metadata() {
                let _ = std::fs::set_permissions(&target, metadata.permissions());
            }
        }
    }
    Ok(())
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn install_dmg(staged: &StagedUpdate) -> Result<()> {
    Err(UpdateError::Install(format!(
        "install the disk image manually: {}",
        staged.path.display()
    )))
}

/// Remove pdm-old-*.exe backups from previous bare-exe updates; cleaned
/// next start (Windows locks just-replaced running binary).
pub fn cleanup_stale_backups() {
    #[cfg(windows)]
    {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let Some(dir) = exe.parent() else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with("pdm-old-") && name.ends_with(".exe") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pdm-installer-test-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn disk_space_check_passes_for_zero_need() {
        let dir = temp_dir("disk");
        assert!(check_disk_space(&dir, 0).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_executable_swaps_and_keeps_backup() {
        let dir = temp_dir("swap");
        let exe = dir.join("pdm");
        let staged = dir.join("staged.bin");
        let backup = dir.join("pdm.bak-test");
        std::fs::write(&exe, b"old-binary").unwrap();
        std::fs::write(&staged, b"new-binary").unwrap();

        replace_executable(&staged, &exe, &backup).expect("swap succeeds");

        assert_eq!(std::fs::read(&exe).unwrap(), b"new-binary");
        assert_eq!(std::fs::read(&backup).unwrap(), b"old-binary");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_executable_failure_leaves_original_intact() {
        let dir = temp_dir("fail");
        let exe = dir.join("pdm");
        let backup = dir.join("pdm.bak-test");
        std::fs::write(&exe, b"still-running").unwrap();

        // Staged file does not exist: the swap must fail before touching exe.
        let result = replace_executable(&dir.join("missing.bin"), &exe, &backup);
        assert!(result.is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"still-running");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
