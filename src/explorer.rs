use crate::error::{AppError, AppResult};
use crate::model::WindowsVersionInfo;
use std::path::Path;

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HINSTANCE};
    use windows::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
        RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_TERMINATE, TerminateProcess,
    };
    use windows::Win32::UI::Shell::{
        SEE_MASK_NOCLOSEPROCESS, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHELLEXECUTEINFOW,
        ShellExecuteExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn read_reg_string(
        root: windows::Win32::System::Registry::HKEY,
        subkey: PCWSTR,
        value: PCWSTR,
    ) -> Option<String> {
        unsafe {
            let mut key = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(root, subkey, Some(0), KEY_READ, &mut key).is_err() {
                return None;
            }
            let mut val_type = REG_VALUE_TYPE::default();
            let mut len = 0u32;
            let status = RegQueryValueExW(key, value, None, Some(&mut val_type), None, Some(&mut len));
            if status.is_err() || len == 0 || val_type != REG_SZ {
                let _ = RegCloseKey(key);
                return None;
            }
            let mut buf = vec![0u8; len as usize];
            let status = RegQueryValueExW(
                key,
                value,
                None,
                Some(&mut val_type),
                Some(buf.as_mut_ptr()),
                Some(&mut len),
            );
            let _ = RegCloseKey(key);
            if status.is_err() {
                return None;
            }
            let u16s: Vec<u16> = buf[..len as usize]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
            Some(String::from_utf16_lossy(&u16s[..end]))
        }
    }

    pub fn is_elevated() -> bool {
        unsafe {
            let mut token = HANDLE::default();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
                return false;
            }
            let mut elevation = TOKEN_ELEVATION::default();
            let mut returned = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut returned,
            )
            .is_ok();
            let _ = CloseHandle(token);
            ok && elevation.TokenIsElevated != 0
        }
    }

    pub fn detect_windows_version() -> WindowsVersionInfo {
        let subkey = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
        let product_name_raw = read_reg_string(HKEY_LOCAL_MACHINE, subkey, w!("ProductName"))
            .unwrap_or_else(|| "Windows".to_string());
        let display_version = read_reg_string(HKEY_LOCAL_MACHINE, subkey, w!("DisplayVersion"))
            .or_else(|| read_reg_string(HKEY_LOCAL_MACHINE, subkey, w!("ReleaseId")))
            .unwrap_or_default();
        let build_str = read_reg_string(HKEY_LOCAL_MACHINE, subkey, w!("CurrentBuildNumber"))
            .or_else(|| read_reg_string(HKEY_LOCAL_MACHINE, subkey, w!("CurrentBuild")))
            .unwrap_or_else(|| "0".to_string());
        let build_number = build_str.trim().parse::<u32>().unwrap_or(0);
        let is_windows_11 = build_number >= 22000;

        // Windows 11 still reports "Windows 10 ..." in ProductName registry value
        let product_name = if is_windows_11 && product_name_raw.contains("Windows 10") {
            product_name_raw.replace("Windows 10", "Windows 11")
        } else {
            product_name_raw
        };

        WindowsVersionInfo {
            product_name,
            display_version,
            build_number,
            is_windows_11,
        }
    }

    /// Detects whether Windows apps use Light theme (defaults to true).
    pub fn windows_prefers_light_theme() -> bool {
        let subkey = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        unsafe {
            let mut key = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, &mut key).is_err() {
                return true;
            }
            let mut val_type = REG_VALUE_TYPE::default();
            let mut data = [0u8; 4];
            let mut len = 4u32;
            let ok = RegQueryValueExW(
                key,
                w!("AppsUseLightTheme"),
                None,
                Some(&mut val_type),
                Some(data.as_mut_ptr()),
                Some(&mut len),
            )
            .is_ok();
            let _ = RegCloseKey(key);
            if ok && len == 4 {
                u32::from_le_bytes(data) != 0
            } else {
                true
            }
        }
    }

    pub fn notify_shell_associations_changed() {
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        }
    }

    pub fn restart_explorer() -> AppResult<()> {
        let mut terminated_any = false;
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
                .map_err(|e| AppError::Explorer(format!("Failed to snapshot processes: {e}")))?;

            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };

            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    let end = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let exe_name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                    if exe_name.eq_ignore_ascii_case("explorer.exe") {
                        if let Ok(proc_handle) =
                            OpenProcess(PROCESS_TERMINATE, false, entry.th32ProcessID)
                        {
                            let _ = TerminateProcess(proc_handle, 0);
                            let _ = CloseHandle(proc_handle);
                            terminated_any = true;
                        }
                    }
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
        }

        if terminated_any {
            std::thread::sleep(std::time::Duration::from_millis(650));
        }

        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
        let explorer_exe = Path::new(&windir).join("explorer.exe");

        std::process::Command::new(&explorer_exe)
            .spawn()
            .map_err(|e| AppError::Explorer(format!("Failed to launch explorer.exe: {e}")))?;

        std::thread::sleep(std::time::Duration::from_millis(300));
        notify_shell_associations_changed();
        Ok(())
    }

    pub fn relaunch_as_admin() -> AppResult<()> {
        let exe_path = std::env::current_exe()
            .map_err(|e| AppError::Explorer(format!("Cannot locate executable: {e}")))?;
        let exe_wide = to_wide(&exe_path.to_string_lossy());
        let verb_wide = to_wide("runas");

        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: PCWSTR(verb_wide.as_ptr()),
            lpFile: PCWSTR(exe_wide.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            hInstApp: HINSTANCE::default(),
            ..Default::default()
        };

        unsafe {
            ShellExecuteExW(&mut sei).map_err(|e| {
                AppError::Explorer(format!(
                    "Elevation prompt was cancelled or failed: {e}"
                ))
            })?;
            if !sei.hProcess.is_invalid() {
                let _ = CloseHandle(sei.hProcess);
            }
        }
        Ok(())
    }

    pub fn open_folder_in_explorer(path: &Path) -> AppResult<()> {
        let _ = std::fs::create_dir_all(path);
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map_err(|e| AppError::Explorer(format!("Failed to open Explorer: {e}")))?;
        Ok(())
    }
}

#[cfg(windows)]
pub use imp::*;

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    false
}

#[cfg(not(windows))]
pub fn detect_windows_version() -> WindowsVersionInfo {
    WindowsVersionInfo {
        product_name: "Non-Windows (Build/Test Host)".to_string(),
        display_version: String::new(),
        build_number: 0,
        is_windows_11: false,
    }
}

#[cfg(not(windows))]
pub fn windows_prefers_light_theme() -> bool {
    true
}

#[cfg(not(windows))]
pub fn notify_shell_associations_changed() {}

#[cfg(not(windows))]
pub fn restart_explorer() -> AppResult<()> {
    Err(AppError::Explorer(
        "Explorer restart is only available on Windows.".to_string(),
    ))
}

#[cfg(not(windows))]
pub fn relaunch_as_admin() -> AppResult<()> {
    Err(AppError::Explorer(
        "UAC elevation is only available on Windows.".to_string(),
    ))
}

#[cfg(not(windows))]
pub fn open_folder_in_explorer(_path: &Path) -> AppResult<()> {
    Err(AppError::Explorer(
        "Opening File Explorer is only available on Windows.".to_string(),
    ))
}
