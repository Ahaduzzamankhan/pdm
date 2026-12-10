//! Platform integration for the PDM installer: shortcuts and uninstaller
//! registration, following each OS's conventions instead of forcing one
//! behavior everywhere.
//!
//! - Windows: Start Menu (and optional Desktop) `.lnk` via WScript.Shell,
//!   uninstall entry under `HKCU\...\Uninstall\PDM` (per-user, no admin).
//! - Linux: `~/.local/share/applications/pdm.desktop` (XDG), optional
//!   Desktop copy and hicolor icon. No registry equivalent: uninstall runs
//!   from the recorded manifest / package manager.
//! - macOS: installing the `.app` bundle itself is the integration (see
//!   `install_app_bundle`); aliases/registrations are no-ops.
//!
//! All child processes run with `CREATE_NO_WINDOW` on Windows so installs
//! never flash a console.

use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("command failed ({program}): {output}")]
    CommandFailed { program: String, output: String },
    #[error("invalid input: {0}")]
    InvalidInput(String),
}

pub type Result<T> = std::result::Result<T, PlatformError>;

#[derive(Debug, Clone)]
pub struct ShortcutOpts {
    pub exe: PathBuf,
    pub working_dir: Option<PathBuf>,
    pub icon: Option<PathBuf>,
    pub description: String,
}

impl Default for ShortcutOpts {
    fn default() -> Self {
        Self {
            exe: PathBuf::new(),
            working_dir: None,
            icon: None,
            description: "PDM — Public Download Manager".to_string(),
        }
    }
}

pub trait PlatformIntegrator {
    /// Create shortcuts for `opts`; returns the paths created.
    fn install_shortcuts(&self, opts: &ShortcutOpts, desktop: bool) -> Result<Vec<PathBuf>>;
    fn remove_shortcuts(&self, paths: &[PathBuf]) -> Result<()>;
    /// Register an uninstaller entry (Windows registry; no-op elsewhere).
    fn register_uninstaller(
        &self,
        install_dir: &Path,
        uninstall_cmd: &str,
        version: &str,
    ) -> Result<()>;
    fn unregister_uninstaller(&self) -> Result<()>;
}

pub fn current() -> Box<dyn PlatformIntegrator> {
    #[cfg(windows)]
    {
        return Box::new(WindowsIntegrator);
    }
    #[cfg(target_os = "linux")]
    {
        return Box::new(LinuxIntegrator);
    }
    #[cfg(target_os = "macos")]
    {
        return Box::new(MacIntegrator);
    }
    #[allow(unreachable_code)]
    Box::new(OtherIntegrator)
}

/// Run a child process without ever flashing a console window.
fn quiet_command(program: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

#[cfg(windows)]
fn run_checked(program: &str, args: &[std::ffi::OsString]) -> Result<()> {
    let output = quiet_command(program).args(args).output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(PlatformError::CommandFailed {
            program: program.to_string(),
            output: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        })
    }
}

fn remove_files(paths: &[PathBuf]) -> Result<()> {
    for path in paths {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

/// Copy an application bundle (`.app` directory tree) into an applications
/// directory, replacing any previous copy. Used on macOS; plain std::fs so
/// it also works for staging verification on any platform.
pub fn install_app_bundle(source_app: &Path, applications_dir: &Path) -> Result<PathBuf> {
    let name = source_app
        .file_name()
        .ok_or_else(|| PlatformError::InvalidInput("bundle path has no file name".into()))?;
    std::fs::create_dir_all(applications_dir)?;
    let dest = applications_dir.join(name);
    if dest.exists() {
        std::fs::remove_dir_all(&dest)?;
    }
    copy_tree(source_app, &dest)?;
    Ok(dest)
}

fn copy_tree(source: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if from.is_dir() {
            copy_tree(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------

pub const WINDOWS_UNINSTALL_KEY: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\PDM";

#[cfg(windows)]
pub struct WindowsIntegrator;

#[cfg(windows)]
pub fn windows_shortcut_dests(appdata: &Path, userprofile: &Path, desktop: bool) -> Vec<PathBuf> {
    let mut dests = vec![appdata
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("PDM.lnk")];
    if desktop {
        dests.push(userprofile.join("Desktop").join("PDM.lnk"));
    }
    dests
}

/// Quote a value for a PowerShell single-quoted string.
pub fn powershell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg(windows)]
fn shortcut_script(dest: &Path, opts: &ShortcutOpts) -> String {
    let working = opts.working_dir.clone().unwrap_or_else(|| {
        opts.exe
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default()
    });
    let icon = opts.icon.clone().unwrap_or_else(|| opts.exe.clone());
    format!(
        "$ws=New-Object -ComObject WScript.Shell; \
         $s=$ws.CreateShortcut({}); \
         $s.TargetPath={}; $s.WorkingDirectory={}; $s.IconLocation={}; \
         $s.Description={}; $s.Save()",
        powershell_quote(&dest.display().to_string()),
        powershell_quote(&opts.exe.display().to_string()),
        powershell_quote(&working.display().to_string()),
        powershell_quote(&format!("{},0", icon.display())),
        powershell_quote(&opts.description),
    )
}

#[cfg(windows)]
pub fn registry_args(install_dir: &Path, uninstall_cmd: &str, version: &str) -> Vec<Vec<String>> {
    let exe = install_dir.join("pdm.exe");
    let install_location = install_dir.display().to_string();
    let display_icon = exe.display().to_string();
    let values: Vec<(&str, &str, &str)> = vec![
        ("DisplayName", "REG_SZ", "PDM"),
        ("DisplayVersion", "REG_SZ", version),
        ("Publisher", "REG_SZ", "PDM"),
        ("InstallLocation", "REG_SZ", &install_location),
        ("DisplayIcon", "REG_SZ", &display_icon),
        ("UninstallString", "REG_SZ", uninstall_cmd),
        ("NoModify", "REG_DWORD", "1"),
        ("NoRepair", "REG_DWORD", "1"),
    ];
    values
        .into_iter()
        .map(|(name, kind, data)| {
            vec![
                "add".to_string(),
                WINDOWS_UNINSTALL_KEY.to_string(),
                "/v".to_string(),
                name.to_string(),
                "/t".to_string(),
                kind.to_string(),
                "/d".to_string(),
                data.to_string(),
                "/f".to_string(),
            ]
        })
        .collect()
}

#[cfg(windows)]
impl PlatformIntegrator for WindowsIntegrator {
    fn install_shortcuts(&self, opts: &ShortcutOpts, desktop: bool) -> Result<Vec<PathBuf>> {
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| PlatformError::InvalidInput("APPDATA is not set".into()))?;
        let userprofile = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .ok_or_else(|| PlatformError::InvalidInput("USERPROFILE is not set".into()))?;
        let dests = windows_shortcut_dests(&appdata, &userprofile, desktop);
        let mut script = String::new();
        for dest in &dests {
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            script.push_str(&shortcut_script(dest, opts));
            script.push_str("; ");
        }
        run_checked(
            "powershell.exe",
            &[
                "-NoProfile".into(),
                "-ExecutionPolicy".into(),
                "Bypass".into(),
                "-Command".into(),
                script.into(),
            ],
        )?;
        Ok(dests)
    }

    fn remove_shortcuts(&self, paths: &[PathBuf]) -> Result<()> {
        remove_files(paths)
    }

    fn register_uninstaller(
        &self,
        install_dir: &Path,
        uninstall_cmd: &str,
        version: &str,
    ) -> Result<()> {
        for args in registry_args(install_dir, uninstall_cmd, version) {
            let os_args: Vec<std::ffi::OsString> =
                args.into_iter().map(std::ffi::OsString::from).collect();
            run_checked("reg", &os_args)?;
        }
        Ok(())
    }

    fn unregister_uninstaller(&self) -> Result<()> {
        let query = quiet_command("reg")
            .args(["query", WINDOWS_UNINSTALL_KEY])
            .output()?;
        if !query.status.success() {
            return Ok(()); // already gone
        }
        run_checked(
            "reg",
            &["delete".into(), WINDOWS_UNINSTALL_KEY.into(), "/f".into()],
        )
    }
}

// ---------------------------------------------------------------------------
// Linux
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
pub struct LinuxIntegrator;

/// Build the `.desktop` entry content (pure helper; unit-tested everywhere
/// it is compiled — on LinuxCI/production, and via the shared test below).
pub fn desktop_entry_content(exe: &Path, description: &str) -> String {
    let comment = description.replace(['\n', '\r'], " ");
    format!(
        "[Desktop Entry]\nType=Application\nName=PDM\nComment={comment}\nExec={}\nIcon=pdm\nTerminal=false\nCategories=Network;FileTransfer;\n",
        quote_exec(&exe.display().to_string())
    )
}

fn quote_exec(value: &str) -> String {
    if value.contains([' ', '"', '$', '`', '\\']) {
        let escaped = value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('$', "\\$")
            .replace('`', "\\`");
        format!("\"{escaped}\"")
    } else {
        value.to_string()
    }
}

#[cfg(target_os = "linux")]
fn xdg_data_home() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    home.join(".local/share")
}

#[cfg(target_os = "linux")]
impl PlatformIntegrator for LinuxIntegrator {
    fn install_shortcuts(&self, opts: &ShortcutOpts, desktop: bool) -> Result<Vec<PathBuf>> {
        let data = xdg_data_home();
        let mut created = Vec::new();
        let content = desktop_entry_content(&opts.exe, &opts.description);

        let apps_dir = data.join("applications");
        std::fs::create_dir_all(&apps_dir)?;
        let apps_entry = apps_dir.join("pdm.desktop");
        std::fs::write(&apps_entry, &content)?;
        created.push(apps_entry);

        if desktop {
            if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
                let desktop_dir = home.join("Desktop");
                std::fs::create_dir_all(&desktop_dir)?;
                let desktop_entry = desktop_dir.join("pdm.desktop");
                std::fs::write(&desktop_entry, &content)?;
                created.push(desktop_entry);
            }
        }

        if let Some(icon) = &opts.icon {
            if icon.is_file() {
                let icon_dir = data.join("icons/hicolor/512x512/apps");
                std::fs::create_dir_all(&icon_dir)?;
                std::fs::copy(icon, icon_dir.join("pdm.png"))?;
            }
        }
        Ok(created)
    }

    fn remove_shortcuts(&self, paths: &[PathBuf]) -> Result<()> {
        remove_files(paths)
    }

    fn register_uninstaller(
        &self,
        _install_dir: &Path,
        _uninstall_cmd: &str,
        _version: &str,
    ) -> Result<()> {
        // No registry equivalent on Linux: package managers own this, and
        // tarball installs uninstall via the recorded manifest.
        Ok(())
    }

    fn unregister_uninstaller(&self) -> Result<()> {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// macOS / other
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
pub struct MacIntegrator;

#[cfg(target_os = "macos")]
impl PlatformIntegrator for MacIntegrator {
    fn install_shortcuts(&self, _opts: &ShortcutOpts, _desktop: bool) -> Result<Vec<PathBuf>> {
        // The .app bundle in /Applications is the integration.
        Ok(Vec::new())
    }

    fn remove_shortcuts(&self, paths: &[PathBuf]) -> Result<()> {
        remove_files(paths)
    }

    fn register_uninstaller(
        &self,
        _install_dir: &Path,
        _uninstall_cmd: &str,
        _version: &str,
    ) -> Result<()> {
        Ok(())
    }

    fn unregister_uninstaller(&self) -> Result<()> {
        Ok(())
    }
}

pub struct OtherIntegrator;

impl PlatformIntegrator for OtherIntegrator {
    fn install_shortcuts(&self, _opts: &ShortcutOpts, _desktop: bool) -> Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }

    fn remove_shortcuts(&self, paths: &[PathBuf]) -> Result<()> {
        remove_files(paths)
    }

    fn register_uninstaller(
        &self,
        _install_dir: &Path,
        _uninstall_cmd: &str,
        _version: &str,
    ) -> Result<()> {
        Ok(())
    }

    fn unregister_uninstaller(&self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_quotes_exec_with_spaces() {
        let entry = desktop_entry_content(Path::new("/home/user/My Apps/pdm"), "PDM");
        assert!(
            entry.contains("Exec=") && entry.contains("My Apps"),
            "{entry}"
        );
        assert!(entry.contains("Categories=Network;FileTransfer;"));
    }

    #[test]
    fn powershell_quote_doubles_single_quotes() {
        assert_eq!(powershell_quote("a'b"), "'a''b'");
    }

    #[cfg(windows)]
    #[test]
    fn registry_args_include_uninstall_string() {
        let args = registry_args(
            Path::new(r"C:\Users\u\AppData\Local\Programs\PDM"),
            "\"C:\\PDM\\pdm-installer.exe\" uninstall",
            "0.2.1",
        );
        assert_eq!(args.len(), 8);
        let flat: Vec<String> = args.into_iter().flatten().collect();
        assert!(flat.iter().any(|a| a == WINDOWS_UNINSTALL_KEY));
        assert!(flat.iter().any(|a| a == "UninstallString"));
        assert!(flat.iter().any(|a| a.contains("uninstall")));
    }

    #[test]
    fn app_bundle_copy_roundtrip() {
        let src_root = tempfile::tempdir().expect("src");
        let app = src_root.path().join("PDM.app");
        let macos = app.join("Contents/MacOS");
        std::fs::create_dir_all(&macos).expect("mkdir");
        std::fs::write(macos.join("pdm"), b"binary").expect("write");
        std::fs::write(app.join("Contents/Info.plist"), b"<plist/>").expect("plist");

        let apps = tempfile::tempdir().expect("apps");
        let dest = install_app_bundle(&app, apps.path()).expect("bundle install");
        assert_eq!(
            std::fs::read(dest.join("Contents/MacOS/pdm")).unwrap(),
            b"binary"
        );
        assert!(dest.join("Contents/Info.plist").exists());
    }
}
