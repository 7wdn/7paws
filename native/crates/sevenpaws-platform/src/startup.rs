use std::{ffi::OsStr, os::windows::ffi::OsStrExt, path::Path};

use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND,
            ERROR_INVALID_PARAMETER, GetLastError, HANDLE, WAIT_OBJECT_0,
        },
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            Registry::{
                HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
                RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
            },
            Threading::{
                CreateMutexW, GetCurrentProcess, OpenProcess, OpenProcessToken,
                PROCESS_SYNCHRONIZE, WaitForSingleObject,
            },
        },
        UI::{
            Shell::{
                SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::{
                MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW, SW_SHOWNORMAL,
            },
        },
    },
    core::{HRESULT, PCWSTR, w},
};

pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn acquire_instance() -> Result<Option<InstanceGuard>, String> {
    let handle = unsafe { CreateMutexW(None, true, w!("Local\\com.qoder.7paws.SingleInstance")) }
        .map_err(|e| e.to_string())?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(handle);
        }
        return Ok(None);
    }
    Ok(Some(InstanceGuard(handle)))
}

pub fn wait_for_parent(pid: u32) -> Result<(), String> {
    if pid == 0 || pid == std::process::id() {
        return Err("Invalid restart process id.".into());
    }
    let handle = match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
        Ok(handle) => handle,
        Err(err) if err.code() == HRESULT::from_win32(ERROR_INVALID_PARAMETER.0) => return Ok(()),
        Err(err) => return Err(err.to_string()),
    };
    let result = unsafe { WaitForSingleObject(handle, 15_000) };
    unsafe {
        let _ = CloseHandle(handle);
    }
    if result == WAIT_OBJECT_0 {
        Ok(())
    } else {
        Err("The previous 7paws process did not exit in time.".into())
    }
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = 0;
        let result = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        let _ = CloseHandle(token);
        result.is_ok() && elevation.TokenIsElevated != 0
    }
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(Some(0)).collect()
}

pub fn quote_argument(value: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for ch in value.chars() {
        if ch == '\\' {
            slashes += 1;
            continue;
        }
        if ch == '"' {
            out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
        } else {
            out.extend(std::iter::repeat_n('\\', slashes));
        }
        slashes = 0;
        out.push(ch);
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
    out
}

pub fn request_admin(args: &[String]) -> Result<bool, String> {
    if is_elevated() {
        return Ok(false);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut forwarded = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--wait-pid" {
            args.next();
        } else {
            forwarded.push(quote_argument(arg));
        }
    }
    forwarded.push(format!("--wait-pid {}", std::process::id()));
    let file = wide(exe.as_os_str());
    let parameters = wide(OsStr::new(&forwarded.join(" ")));
    let directory = wide(exe.parent().unwrap_or(Path::new(".")).as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        lpDirectory: PCWSTR(directory.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    com.ok().map_err(|e| e.to_string())?;
    let result = unsafe { ShellExecuteExW(&mut info) };
    unsafe {
        if !info.hProcess.is_invalid() {
            let _ = CloseHandle(info.hProcess);
        }
        CoUninitialize();
    }
    match result {
        Ok(()) => Ok(true),
        Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

struct RegistryKey(HKEY);
impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

pub fn set_autostart(enabled: bool, exe: &Path) -> Result<(), String> {
    let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let mut handle = HKEY::default();
    let result = unsafe {
        if enabled {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey,
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut handle,
                None,
            )
        } else {
            RegOpenKeyExW(HKEY_CURRENT_USER, subkey, None, KEY_SET_VALUE, &mut handle)
        }
    };
    if !enabled && result == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    result.ok().map_err(|e| e.to_string())?;
    let key = RegistryKey(handle);
    if enabled {
        let command = wide(OsStr::new(&quote_argument(&exe.to_string_lossy())));
        let bytes: Vec<u8> = command.into_iter().flat_map(u16::to_le_bytes).collect();
        unsafe { RegSetValueExW(key.0, w!("7paws"), None, REG_SZ, Some(&bytes)) }
            .ok()
            .map_err(|e| e.to_string())?;
    } else {
        let result = unsafe { RegDeleteValueW(key.0, w!("7paws")) };
        if result != ERROR_FILE_NOT_FOUND {
            result.ok().map_err(|e| e.to_string())?;
        }
    }
    let result = unsafe { RegDeleteValueW(key.0, w!("CatPet")) };
    if result != ERROR_FILE_NOT_FOUND {
        result.ok().map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn create_desktop_shortcut() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy().replace('\'', "''");
    let work_dir = exe
        .rsplit_once('\\')
        .map(|(parent, _)| parent)
        .unwrap_or("")
        .replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference = 'Stop'; $desktop = [Environment]::GetFolderPath('Desktop'); $lnk = Join-Path $desktop '7paws.lnk'; $ws = New-Object -ComObject WScript.Shell; $s = $ws.CreateShortcut($lnk); $s.TargetPath = '{exe}'; $s.WorkingDirectory = '{work_dir}'; $s.IconLocation = '{exe},0'; $s.Description = '7paws desktop pet'; $s.Save(); if (-not (Test-Path $lnk)) {{ throw 'Shortcut file was not created' }}",
        exe = exe,
        work_dir = work_dir,
    );
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("could not start PowerShell: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if error.is_empty() {
            "could not create desktop shortcut".into()
        } else {
            format!("could not create desktop shortcut: {error}")
        })
    }
}

pub fn show_error(language: &str, detail: &str) {
    let message = match language {
        "zh-CN" => format!("未能应用启动设置。\n{detail}"),
        "zh-TW" => format!("未能套用啟動設定。\n{detail}"),
        _ => format!("Could not apply the startup setting.\n{detail}"),
    };
    let message = wide(OsStr::new(&message));
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(message.as_ptr()),
            w!("7paws"),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub fn show_info(detail: &str) {
    let title = wide(OsStr::new("7paws"));
    let message = wide(OsStr::new(detail));
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(message.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

pub fn show_shortcut_error(language: &str, detail: &str) {
    let message = match language {
        "zh-CN" => format!("创建桌面快捷方式失败。\n{detail}"),
        "zh-TW" => format!("建立桌面捷徑失敗。\n{detail}"),
        _ => format!("Could not create the desktop shortcut.\n{detail}"),
    };
    let title = wide(OsStr::new("7paws"));
    let message = wide(OsStr::new(&message));
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(message.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn admin_restart_message(language: &str, error: Option<&str>) -> String {
    let (canceled, failed, limitation) = match language {
        "zh-CN" => (
            "已取消以管理员身份重启。",
            "未能以管理员身份重启。",
            "小猫会继续以普通权限运行。在任务管理器等管理员窗口内，键盘和鼠标动作仍可能无法同步。可在设置中再次选择“以管理员身份重启”。",
        ),
        "zh-TW" => (
            "已取消以系統管理員身分重新啟動。",
            "未能以系統管理員身分重新啟動。",
            "小貓會繼續以一般權限執行。在工作管理員等系統管理員視窗內，鍵盤和滑鼠動作仍可能無法同步。可在設定中再次選擇「以系統管理員身分重新啟動」。",
        ),
        _ => (
            "The administrator restart was canceled.",
            "Could not restart as administrator.",
            "7paws will continue with standard permissions. Keyboard and mouse actions in Task Manager and other administrator windows may still not sync. You can choose \"Restart as administrator\" again in Settings.",
        ),
    };
    match error {
        Some(detail) => format!("{failed}\n{detail}\n\n{limitation}"),
        None => format!("{canceled}\n\n{limitation}"),
    }
}

pub fn show_admin_restart_feedback(language: &str, error: Option<&str>) {
    let message = wide(OsStr::new(&admin_restart_message(language, error)));
    let icon = if error.is_some() {
        MB_ICONERROR
    } else {
        MB_ICONINFORMATION
    };
    unsafe {
        let _ = MessageBoxW(None, PCWSTR(message.as_ptr()), w!("7paws"), MB_OK | icon);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_arguments_are_quoted_without_losing_backslashes() {
        assert_eq!(
            quote_argument(r"E:\Tools\7paws\7paws.exe"),
            r#""E:\Tools\7paws\7paws.exe""#
        );
        assert_eq!(quote_argument(r"E:\My Cats\"), r#""E:\My Cats\\""#);
        assert_eq!(quote_argument("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote_argument(""), "\"\"");
    }

    #[test]
    fn process_token_can_be_inspected_without_requesting_elevation() {
        let _ = is_elevated();
    }
}
