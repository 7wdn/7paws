//! Per-user startup and process coordination on macOS.

use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct InstanceGuard(File);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is unavailable".into())
}

pub fn acquire_instance() -> Result<Option<InstanceGuard>, String> {
    let directory = home()?.join("Library/Application Support/7paws");
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(directory.join("instance.lock"))
        .map_err(|e| e.to_string())?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        Ok(Some(InstanceGuard(file)))
    } else {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::WouldBlock {
            Ok(None)
        } else {
            Err(error.to_string())
        }
    }
}

pub fn wait_for_parent(pid: u32) -> Result<(), String> {
    let pid = i32::try_from(pid).map_err(|e| e.to_string())?;
    if pid <= 0 {
        return Err("invalid parent process".into());
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    while unsafe { libc::kill(pid, 0) } == 0 {
        if Instant::now() >= deadline {
            return Err("previous instance did not exit".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

pub fn is_elevated() -> bool {
    false
}

pub fn request_admin(_args: &[String]) -> Result<bool, String> {
    Err("administrator restart is available on Windows only".into())
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn launch_agent(exe: &Path) -> String {
    let arguments = if let Some(bundle) = exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
    {
        format!(
            "<string>/usr/bin/open</string><string>-a</string><string>{}</string>",
            escape(&bundle.to_string_lossy())
        )
    } else {
        format!("<string>{}</string>", escape(&exe.to_string_lossy()))
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict>\n\
         <key>Label</key><string>com.qoder.7paws</string>\n\
         <key>ProgramArguments</key><array>{arguments}</array>\n\
         <key>RunAtLoad</key><true/><key>KeepAlive</key><false/>\n\
         </dict></plist>\n"
    )
}

pub fn set_autostart(enabled: bool, exe: &Path) -> Result<(), String> {
    let directory = home()?.join("Library/LaunchAgents");
    let path = directory.join("com.qoder.7paws.plist");
    if !enabled {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        };
    }
    fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, launch_agent(exe)).map_err(|e| e.to_string())?;
    fs::rename(&temporary, path).map_err(|e| e.to_string())
}

pub fn show_error(_language: &str, detail: &str) {
    super::macos_impl::show_alert("7paws", detail);
}

pub fn show_admin_restart_feedback(language: &str, error: Option<&str>) {
    if let Some(error) = error {
        show_error(language, error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_startup_uses_launch_services_and_escapes_xml() {
        let xml = launch_agent(Path::new(
            "/Applications/Cat & Kitten.app/Contents/MacOS/7paws",
        ));
        assert!(xml.contains("<string>/usr/bin/open</string><string>-a</string>"));
        assert!(xml.contains("Cat &amp; Kitten.app</string>"));
        assert!(!xml.contains("MacOS/7paws"));
        assert!(launch_agent(Path::new("/tmp/7paws")).contains("<string>/tmp/7paws</string>"));
    }
}
