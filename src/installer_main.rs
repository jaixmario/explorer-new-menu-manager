#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Layout, Margin,
    Rect, RichText, Sense, Stroke, Vec2,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const APP_NAME: &str = "Explorer New Menu Manager";
const APP_EXE: &str = "ExplorerNewMenuManager.exe";
const UNINSTALL_EXE: &str = "Uninstall.exe";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const PUBLISHER: &str = "Explorer New Menu Manager";
const UNINSTALL_REG_PATH: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ExplorerNewMenuManager";

/// Compressed release binary of ExplorerNewMenuManager.exe (deflated before building Setup).
#[cfg(windows)]
const APP_PAYLOAD_DEFLATED: &[u8] = include_bytes!("../target/release/payload.deflate");

#[cfg(not(windows))]
const APP_PAYLOAD_DEFLATED: &[u8] = &[];

fn decompress_payload() -> Result<Vec<u8>, String> {
    miniz_oxide::inflate::decompress_to_vec(APP_PAYLOAD_DEFLATED)
        .map_err(|e| format!("Failed to unpack embedded app payload: {e:?}"))
}

// ---------------------------------------------------------------------------
// Minimal Win32 helpers (elevation, theme, Uninstall key, relaunch)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HINSTANCE};
    use windows::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_DWORD,
        REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW,
        RegDeleteTreeW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize, IPersistFile,
    };
    use windows::Win32::UI::Shell::{
        IShellLinkW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW, ShellLink,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{Interface, PCWSTR, w};

    /// Creates a real Windows `.lnk` shortcut directly via COM (`IShellLinkW` + `IPersistFile`).
    /// Runs in <1ms with zero subprocesses or PowerShell overhead.
    pub fn create_shortcut_native(
        lnk_path: &Path,
        target: &Path,
        working_dir: &Path,
        description: &str,
    ) -> Result<(), String> {
        if let Some(parent) = lnk_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let should_uninit = hr.is_ok();
            let result = (|| -> Result<(), String> {
                let shell_link: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                        .map_err(|e| format!("CoCreateInstance(ShellLink) failed: {e}"))?;

                let target_w = wide(&target.to_string_lossy());
                let dir_w = wide(&working_dir.to_string_lossy());
                let desc_w = wide(description);
                let lnk_w = wide(&lnk_path.to_string_lossy());

                shell_link
                    .SetPath(PCWSTR(target_w.as_ptr()))
                    .map_err(|e| format!("SetPath failed: {e}"))?;
                shell_link
                    .SetWorkingDirectory(PCWSTR(dir_w.as_ptr()))
                    .map_err(|e| format!("SetWorkingDirectory failed: {e}"))?;
                shell_link
                    .SetIconLocation(PCWSTR(target_w.as_ptr()), 0)
                    .map_err(|e| format!("SetIconLocation failed: {e}"))?;
                shell_link
                    .SetDescription(PCWSTR(desc_w.as_ptr()))
                    .map_err(|e| format!("SetDescription failed: {e}"))?;

                let persist: IPersistFile = shell_link
                    .cast()
                    .map_err(|e| format!("QueryInterface(IPersistFile) failed: {e}"))?;
                persist
                    .Save(PCWSTR(lnk_w.as_ptr()), true)
                    .map_err(|e| format!("IPersistFile::Save failed: {e}"))?;
                Ok(())
            })();
            if should_uninit {
                CoUninitialize();
            }
            result
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn is_elevated() -> bool {
        unsafe {
            let mut token = HANDLE::default();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
                return false;
            }
            let mut elev = TOKEN_ELEVATION::default();
            let mut len = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                Some((&mut elev as *mut TOKEN_ELEVATION).cast()),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut len,
            )
            .is_ok();
            let _ = CloseHandle(token);
            ok && elev.TokenIsElevated != 0
        }
    }

    pub fn prefers_light_theme() -> bool {
        unsafe {
            let mut key = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                Some(0),
                KEY_READ,
                &mut key,
            )
            .is_err()
            {
                return false;
            }
            let mut ty = REG_VALUE_TYPE::default();
            let mut buf = [0u8; 4];
            let mut len = 4u32;
            let ok = RegQueryValueExW(
                key,
                w!("AppsUseLightTheme"),
                None,
                Some(&mut ty),
                Some(buf.as_mut_ptr()),
                Some(&mut len),
            )
            .is_ok();
            let _ = RegCloseKey(key);
            ok && u32::from_le_bytes(buf) != 0
        }
    }

    fn set_sz(key: HKEY, name: &str, value: &str) -> Result<(), String> {
        let name_w = wide(name);
        let bytes: Vec<u8> = value
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let status =
            unsafe { RegSetValueExW(key, PCWSTR(name_w.as_ptr()), Some(0), REG_SZ, Some(&bytes)) };
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("Registry write failed for {name} (code {})", status.0))
        }
    }

    fn set_dword(key: HKEY, name: &str, value: u32) -> Result<(), String> {
        let name_w = wide(name);
        let bytes = value.to_le_bytes();
        let status =
            unsafe { RegSetValueExW(key, PCWSTR(name_w.as_ptr()), Some(0), REG_DWORD, Some(&bytes)) };
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("Registry write failed for {name} (code {})", status.0))
        }
    }

    pub fn write_uninstall_entry(
        all_users: bool,
        install_dir: &Path,
        exe_path: &Path,
        uninstall_exe: &Path,
        size_kb: u32,
    ) -> Result<(), String> {
        let root = if all_users {
            HKEY_LOCAL_MACHINE
        } else {
            HKEY_CURRENT_USER
        };
        let path_w = wide(UNINSTALL_REG_PATH);
        let mut key = HKEY::default();
        let status = unsafe {
            RegCreateKeyExW(
                root,
                PCWSTR(path_w.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut key,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("Cannot create Uninstall registry key (code {})", status.0));
        }
        let uninstall_cmd = format!("\"{}\" --uninstall", uninstall_exe.display());
        let icon = format!("\"{}\",0", exe_path.display());
        let res = (|| {
            set_sz(key, "DisplayName", APP_NAME)?;
            set_sz(key, "DisplayVersion", APP_VERSION)?;
            set_sz(key, "Publisher", PUBLISHER)?;
            set_sz(key, "InstallLocation", &install_dir.to_string_lossy())?;
            set_sz(key, "DisplayIcon", &icon)?;
            set_sz(key, "UninstallString", &uninstall_cmd)?;
            set_dword(key, "EstimatedSize", size_kb)?;
            set_dword(key, "NoModify", 1)?;
            set_dword(key, "NoRepair", 1)?;
            Ok(())
        })();
        unsafe {
            let _ = RegCloseKey(key);
        }
        res
    }

    pub fn remove_uninstall_entry() {
        let path_w = wide(UNINSTALL_REG_PATH);
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(path_w.as_ptr()));
            let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(path_w.as_ptr()));
        }
    }

    pub fn relaunch_as_admin() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe_w = wide(&exe.to_string_lossy());
        let verb_w = wide("runas");
        let args: String = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
        let args_w = wide(&args);
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: PCWSTR(verb_w.as_ptr()),
            lpFile: PCWSTR(exe_w.as_ptr()),
            lpParameters: if args.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(args_w.as_ptr())
            },
            nShow: SW_SHOWNORMAL.0,
            hInstApp: HINSTANCE::default(),
            ..Default::default()
        };
        unsafe {
            ShellExecuteExW(&mut sei).map_err(|e| format!("Elevation cancelled or failed: {e}"))?;
            if !sei.hProcess.is_invalid() {
                let _ = CloseHandle(sei.hProcess);
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod win {
    use super::*;
    pub fn is_elevated() -> bool { false }
    pub fn prefers_light_theme() -> bool { false }
    pub fn write_uninstall_entry(_: bool, _: &Path, _: &Path, _: &Path, _: u32) -> Result<(), String> { Ok(()) }
    pub fn remove_uninstall_entry() {}
    pub fn create_shortcut_native(_: &Path, _: &Path, _: &Path, _: &str) -> Result<(), String> {
        Ok(())
    }
    pub fn relaunch_as_admin() -> Result<(), String> { Ok(()) }
}

// ---------------------------------------------------------------------------
// Shortcut & path helpers
// ---------------------------------------------------------------------------

fn desktop_shortcut_path() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Desktop").join(format!("{APP_NAME}.lnk")))
}

fn start_menu_shortcut_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|p| {
        PathBuf::from(p)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join(format!("{APP_NAME}.lnk"))
    })
}

/// Creates `.lnk` shortcuts natively via Win32 COM (`IShellLinkW`) — instant, zero PowerShell.
fn create_shortcuts_batch(
    shortcuts: &[(PathBuf, &'static str)],
    target: &Path,
    working_dir: &Path,
) -> Vec<String> {
    let mut results = Vec::new();
    for (lnk, label) in shortcuts {
        match win::create_shortcut_native(lnk, target, working_dir, APP_NAME) {
            Ok(()) => results.push(format!("Created {label} shortcut.")),
            Err(e) => results.push(format!("Warning: {label} shortcut failed ({e}).")),
        }
    }
    results
}

fn default_install_dir(elevated: bool) -> PathBuf {
    if elevated {
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
        PathBuf::from(pf).join("ExplorerNewMenuManager")
    } else {
        let local = std::env::var("LOCALAPPDATA")
            .or_else(|_| std::env::var("APPDATA"))
            .unwrap_or_else(|_| r"C:\".to_string());
        PathBuf::from(local).join("Programs").join("ExplorerNewMenuManager")
    }
}

fn is_protected_path(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_lowercase();
    let pf = std::env::var("ProgramFiles").unwrap_or_default().to_lowercase();
    let pfx = std::env::var("ProgramFiles(x86)").unwrap_or_default().to_lowercase();
    (!pf.is_empty() && lower.starts_with(&pf)) || (!pfx.is_empty() && lower.starts_with(&pfx))
}

fn load_win_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for path in [r"C:\Windows\Fonts\SegUIVar.ttf", r"C:\Windows\Fonts\segoeui.ttf"] {
        if Path::new(path).is_file() {
            if let Ok(bytes) = fs::read(path) {
                fonts
                    .font_data
                    .insert("win_ui".to_owned(), Arc::new(FontData::from_owned(bytes)));
                fonts
                    .families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .insert(0, "win_ui".to_owned());
                break;
            }
        }
    }
    for path in [r"C:\Windows\Fonts\CascadiaMono.ttf", r"C:\Windows\Fonts\consola.ttf"] {
        if Path::new(path).is_file() {
            if let Ok(bytes) = fs::read(path) {
                fonts
                    .font_data
                    .insert("win_mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
                fonts
                    .families
                    .entry(FontFamily::Monospace)
                    .or_default()
                    .insert(0, "win_mono".to_owned());
                break;
            }
        }
    }
    ctx.set_fonts(fonts);
}

// ---------------------------------------------------------------------------
// Background worker messages (keeps UI thread 100% responsive!)
// ---------------------------------------------------------------------------

enum WorkerMsg {
    Progress { fraction: f32, status: String },
    InstallDone { exe_path: PathBuf, log: Vec<String> },
    InstallError(String),
    UninstallDone,
    UninstallError(String),
    ElevatedLaunched,
    ElevationError(String),
}

// ---------------------------------------------------------------------------
// WinUI 3 Setup Wizard App
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum WizardStep {
    Configure,
    Installing,
    Done,
    UninstallPrompt,
    Uninstalling,
    UninstallDone,
}

struct SetupApp {
    light_theme: bool,
    theme_applied: bool,
    is_elevated: bool,
    is_uninstall: bool,

    step: WizardStep,
    install_dir: String,
    create_start_menu: bool,
    create_desktop: bool,
    register_apps: bool,
    launch_after: bool,
    remove_user_data: bool,

    progress: f32,
    progress_status: String,
    status_error: Option<String>,
    installed_exe: Option<PathBuf>,
    log_lines: Vec<String>,
    worker_rx: Option<Receiver<WorkerMsg>>,
    elevating: bool,
}

impl SetupApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        load_win_fonts(&cc.egui_ctx);
        let is_elevated = win::is_elevated();
        let light_theme = win::prefers_light_theme();

        let exe_name = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
            .unwrap_or_default();
        let is_uninstall = std::env::args().any(|a| a.eq_ignore_ascii_case("--uninstall"))
            || exe_name == "uninstall.exe";

        let dir = if is_uninstall {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_string_lossy().to_string()))
                .unwrap_or_else(|| default_install_dir(is_elevated).to_string_lossy().to_string())
        } else {
            default_install_dir(is_elevated).to_string_lossy().to_string()
        };

        Self {
            light_theme,
            theme_applied: false,
            is_elevated,
            is_uninstall,
            step: if is_uninstall {
                WizardStep::UninstallPrompt
            } else {
                WizardStep::Configure
            },
            install_dir: dir,
            create_start_menu: true,
            create_desktop: true,
            register_apps: true,
            launch_after: true,
            remove_user_data: false,
            progress: 0.0,
            progress_status: String::new(),
            status_error: None,
            installed_exe: None,
            log_lines: Vec::new(),
            worker_rx: None,
            elevating: false,
        }
    }

    fn colors(&self) -> (Color32, Color32, Color32, Color32, Color32, Color32, Color32, Color32) {
        if self.light_theme {
            (
                Color32::from_rgb(243, 243, 243),
                Color32::from_rgb(255, 255, 255),
                Color32::from_rgb(225, 226, 230),
                Color32::from_rgb(26, 28, 30),
                Color32::from_rgb(97, 100, 106),
                Color32::from_rgb(0, 95, 184),
                Color32::WHITE,
                Color32::from_rgb(15, 123, 15),
            )
        } else {
            (
                Color32::from_rgb(32, 32, 32),
                Color32::from_rgb(43, 43, 45),
                Color32::from_rgb(62, 62, 67),
                Color32::WHITE,
                Color32::from_rgb(176, 178, 184),
                Color32::from_rgb(96, 205, 255),
                Color32::from_rgb(12, 16, 20),
                Color32::from_rgb(108, 203, 95),
            )
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        let (canvas, card, stroke, text, _muted, accent, on_accent, _ok) = self.colors();
        let mut visuals = if self.light_theme {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        visuals.panel_fill = canvas;
        visuals.window_fill = card;
        visuals.extreme_bg_color = if self.light_theme {
            Color32::from_rgb(250, 250, 252)
        } else {
            Color32::from_rgb(35, 35, 38)
        };
        visuals.override_text_color = Some(text);
        visuals.selection.bg_fill = accent;
        visuals.selection.stroke = Stroke::new(1.0, on_accent);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
        visuals.widgets.active.corner_radius = CornerRadius::same(6);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, stroke);
        ctx.set_visuals(visuals);

        let mut style = (*ctx.global_style()).clone();
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(14.0, 6.0);
        style.spacing.interact_size.y = 28.0;
        ctx.set_global_style(style);
        self.theme_applied = true;
    }

    fn draw_icon(&self, ui: &mut egui::Ui, size: f32) {
        let (_, _, _, _, _, accent, on_accent, _) = self.colors();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(size, size), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(10), accent);
        let c = rect.center();
        let half = size * 0.24;
        let thick = (size * 0.085).max(2.5);
        ui.painter().rect_filled(
            Rect::from_center_size(c, Vec2::new(half * 2.0, thick)),
            CornerRadius::same(1),
            on_accent,
        );
        ui.painter().rect_filled(
            Rect::from_center_size(c, Vec2::new(thick, half * 2.0)),
            CornerRadius::same(1),
            on_accent,
        );
    }

    fn start_install(&mut self, ctx: egui::Context) {
        self.status_error = None;
        self.log_lines.clear();

        let target_dir = PathBuf::from(self.install_dir.trim());
        if target_dir.as_os_str().is_empty() {
            self.status_error = Some("Please choose an installation folder.".to_string());
            return;
        }
        if is_protected_path(&target_dir) && !self.is_elevated {
            self.status_error = Some(
                "Installing into Program Files requires Administrator rights. Click 'Run as Admin' or pick a user folder."
                    .to_string(),
            );
            return;
        }

        let create_start_menu = self.create_start_menu;
        let create_desktop = self.create_desktop;
        let register_apps = self.register_apps;
        let elevated = self.is_elevated;
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);
        self.progress = 0.08;
        self.progress_status = "Preparing installation folder...".to_string();
        self.step = WizardStep::Installing;

        std::thread::spawn(move || {
            let mut log = Vec::new();

            let _ = tx.send(WorkerMsg::Progress {
                fraction: 0.15,
                status: "Creating installation folder...".to_string(),
            });
            ctx.request_repaint();

            if let Err(e) = fs::create_dir_all(&target_dir) {
                let _ = tx.send(WorkerMsg::InstallError(format!(
                    "Cannot create install folder: {e}"
                )));
                ctx.request_repaint();
                return;
            }
            log.push(format!("Created folder {}", target_dir.display()));

            let _ = tx.send(WorkerMsg::Progress {
                fraction: 0.35,
                status: format!("Unpacking {APP_EXE}..."),
            });
            ctx.request_repaint();

            let payload_bytes = match decompress_payload() {
                Ok(b) => b,
                Err(e) => {
                    let _ = tx.send(WorkerMsg::InstallError(e));
                    ctx.request_repaint();
                    return;
                }
            };
            let payload_len = payload_bytes.len();
            let exe_path = target_dir.join(APP_EXE);
            if let Err(e) = fs::write(&exe_path, &payload_bytes) {
                let _ = tx.send(WorkerMsg::InstallError(format!(
                    "Could not write {APP_EXE}. If it is currently running, close it and retry. ({e})"
                )));
                ctx.request_repaint();
                return;
            }
            log.push(format!("Installed {}", exe_path.display()));

            let _ = tx.send(WorkerMsg::Progress {
                fraction: 0.55,
                status: "Installing uninstaller...".to_string(),
            });
            ctx.request_repaint();

            let uninstall_exe = target_dir.join(UNINSTALL_EXE);
            if let Ok(self_exe) = std::env::current_exe() {
                if self_exe != uninstall_exe {
                    let _ = fs::copy(&self_exe, &uninstall_exe);
                    log.push(format!("Installed uninstaller {}", uninstall_exe.display()));
                }
            }

            let mut shortcuts = Vec::new();
            if create_start_menu {
                if let Some(lnk) = start_menu_shortcut_path() {
                    shortcuts.push((lnk, "Start Menu"));
                }
            }
            if create_desktop {
                if let Some(lnk) = desktop_shortcut_path() {
                    shortcuts.push((lnk, "Desktop"));
                }
            }
            if !shortcuts.is_empty() {
                let _ = tx.send(WorkerMsg::Progress {
                    fraction: 0.72,
                    status: "Creating shortcuts...".to_string(),
                });
                ctx.request_repaint();
                log.extend(create_shortcuts_batch(&shortcuts, &exe_path, &target_dir));
            }

            if register_apps {
                let _ = tx.send(WorkerMsg::Progress {
                    fraction: 0.90,
                    status: "Registering in Windows Installed Apps...".to_string(),
                });
                ctx.request_repaint();
                let size_kb = (payload_len / 1024).max(1) as u32;
                let all_users = is_protected_path(&target_dir) && elevated;
                match win::write_uninstall_entry(
                    all_users,
                    &target_dir,
                    &exe_path,
                    &uninstall_exe,
                    size_kb,
                ) {
                    Ok(()) => log.push("Registered in Windows Installed Apps.".to_string()),
                    Err(e) => log.push(format!("Warning: {e}")),
                }
            }

            let _ = tx.send(WorkerMsg::Progress {
                fraction: 1.0,
                status: "Done!".to_string(),
            });
            let _ = tx.send(WorkerMsg::InstallDone { exe_path, log });
            ctx.request_repaint();
        });
    }

    fn start_uninstall(&mut self, ctx: egui::Context) {
        self.status_error = None;
        let target_dir = PathBuf::from(self.install_dir.trim());
        let remove_user_data = self.remove_user_data;
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);
        self.progress = 0.2;
        self.progress_status = "Removing shortcuts and files...".to_string();
        self.step = WizardStep::Uninstalling;

        std::thread::spawn(move || {
            if let Some(lnk) = start_menu_shortcut_path() {
                let _ = fs::remove_file(lnk);
            }
            if let Some(lnk) = desktop_shortcut_path() {
                let _ = fs::remove_file(lnk);
            }
            win::remove_uninstall_entry();

            let exe_path = target_dir.join(APP_EXE);
            if exe_path.exists() {
                if let Err(e) = fs::remove_file(&exe_path) {
                    let _ = tx.send(WorkerMsg::UninstallError(format!(
                        "Could not remove {APP_EXE}. Please close it first and try again. ({e})"
                    )));
                    ctx.request_repaint();
                    return;
                }
            }

            if remove_user_data {
                if let Some(local) = std::env::var_os("LOCALAPPDATA") {
                    let data_dir = PathBuf::from(local).join("ExplorerNewMenuManager");
                    let _ = fs::remove_dir_all(data_dir);
                }
            }

            let self_exe = target_dir.join(UNINSTALL_EXE);
            let cmd_str = format!(
                "timeout /t 1 /nobreak >nul & del /f /q \"{}\" & rmdir \"{}\"",
                self_exe.display(),
                target_dir.display()
            );
            let mut cmd = std::process::Command::new("cmd");
            cmd.args(["/C", &cmd_str]);
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            let _ = cmd.spawn();

            let _ = tx.send(WorkerMsg::UninstallDone);
            ctx.request_repaint();
        });
    }

    fn start_elevate(&mut self, ctx: egui::Context) {
        if self.elevating {
            return;
        }
        self.elevating = true;
        self.status_error = None;
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);
        std::thread::spawn(move || {
            match win::relaunch_as_admin() {
                Ok(()) => {
                    let _ = tx.send(WorkerMsg::ElevatedLaunched);
                }
                Err(e) => {
                    let _ = tx.send(WorkerMsg::ElevationError(e));
                }
            }
            ctx.request_repaint();
        });
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        let Some(ref rx) = self.worker_rx else {
            return;
        };
        let mut clear = false;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                WorkerMsg::Progress { fraction, status } => {
                    self.progress = fraction;
                    self.progress_status = status;
                }
                WorkerMsg::InstallDone { exe_path, log } => {
                    self.installed_exe = Some(exe_path);
                    self.log_lines = log;
                    self.step = WizardStep::Done;
                    clear = true;
                }
                WorkerMsg::InstallError(err) => {
                    self.status_error = Some(err);
                    self.step = WizardStep::Configure;
                    clear = true;
                }
                WorkerMsg::UninstallDone => {
                    self.step = WizardStep::UninstallDone;
                    clear = true;
                }
                WorkerMsg::UninstallError(err) => {
                    self.status_error = Some(err);
                    self.step = WizardStep::UninstallPrompt;
                    clear = true;
                }
                WorkerMsg::ElevatedLaunched => {
                    self.elevating = false;
                    clear = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                WorkerMsg::ElevationError(err) => {
                    self.elevating = false;
                    self.status_error = Some(err);
                    clear = true;
                }
            }
        }
        if clear {
            self.worker_rx = None;
        } else {
            // Ensure UI keeps polling smoothly even if cross-thread repaint is coalesced
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
    }
}

impl eframe::App for SetupApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.theme_applied {
            self.apply_theme(&ctx);
        }
        self.poll_worker(&ctx);

        let (canvas, card, stroke, text, muted, accent, on_accent, ok) = self.colors();

        // Bottom Action Bar pinned so buttons are always visible at any DPI
        egui::Panel::bottom("setup_footer")
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(canvas)
                    .stroke(Stroke::new(1.0, stroke))
                    .inner_margin(Margin::symmetric(24, 14)),
            )
            .show(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    match self.step {
                        WizardStep::Configure => {
                            let install_btn = egui::Button::new(
                                RichText::new("Install").size(13.0).strong().color(on_accent),
                            )
                            .fill(accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(108.0, 32.0));
                            if ui.add_enabled(!self.elevating, install_btn).clicked() {
                                self.start_install(ctx.clone());
                            }
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Cancel").size(13.0))
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(88.0, 32.0)),
                                )
                                .clicked()
                            {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            if !self.is_elevated
                                && is_protected_path(Path::new(&self.install_dir))
                            {
                                let lbl = if self.elevating {
                                    "Waiting UAC..."
                                } else {
                                    "Run as Admin"
                                };
                                if ui
                                    .add_enabled(
                                        !self.elevating,
                                        egui::Button::new(RichText::new(lbl).size(12.5))
                                            .corner_radius(CornerRadius::same(6))
                                            .min_size(Vec2::new(108.0, 32.0)),
                                    )
                                    .clicked()
                                {
                                    self.start_elevate(ctx.clone());
                                }
                            }
                        }
                        WizardStep::Installing | WizardStep::Uninstalling => {
                            ui.label(RichText::new("Please wait...").size(12.5).color(muted));
                        }
                        WizardStep::Done => {
                            let finish_btn = egui::Button::new(
                                RichText::new("Finish").size(13.0).strong().color(on_accent),
                            )
                            .fill(accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(108.0, 32.0));
                            if ui.add(finish_btn).clicked() {
                                if self.launch_after {
                                    if let Some(ref exe) = self.installed_exe {
                                        let _ = std::process::Command::new(exe).spawn();
                                    }
                                }
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                        WizardStep::UninstallPrompt => {
                            let remove_btn = egui::Button::new(
                                RichText::new("Uninstall").size(13.0).strong().color(Color32::WHITE),
                            )
                            .fill(Color32::from_rgb(196, 43, 28))
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(108.0, 32.0));
                            if ui.add(remove_btn).clicked() {
                                self.start_uninstall(ctx.clone());
                            }
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Cancel").size(13.0))
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(88.0, 32.0)),
                                )
                                .clicked()
                            {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                        WizardStep::UninstallDone => {
                            let close_btn = egui::Button::new(
                                RichText::new("Close").size(13.0).strong().color(on_accent),
                            )
                            .fill(accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(108.0, 32.0));
                            if ui.add(close_btn).clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                    }
                });
            });

        egui::CentralPanel::default_margins()
            .frame(
                egui::Frame::new()
                    .fill(canvas)
                    .inner_margin(Margin::symmetric(24, 20)),
            )
            .show(ui, |ui| {
                // Header
                ui.horizontal(|ui| {
                    self.draw_icon(ui, 44.0);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        let title = if self.is_uninstall {
                            format!("Uninstall {APP_NAME}")
                        } else {
                            format!("{APP_NAME} Setup")
                        };
                        ui.label(RichText::new(title).size(20.0).strong().color(text));
                        ui.label(
                            RichText::new(format!("Version {APP_VERSION}  •  Windows 10 & Windows 11"))
                                .size(12.0)
                                .color(muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let lbl = if self.light_theme { "Dark" } else { "Light" };
                        if ui
                            .add(
                                egui::Button::new(RichText::new(lbl).size(12.5))
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(Vec2::new(68.0, 30.0)),
                            )
                            .clicked()
                        {
                            self.light_theme = !self.light_theme;
                            self.theme_applied = false;
                        }
                    });
                });

                ui.add_space(16.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .fill(card)
                            .stroke(Stroke::new(1.0, stroke))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(18))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                match self.step {
                                    WizardStep::Configure => {
                                        ui.label(RichText::new("Choose Install Location").size(15.0).strong());
                                        ui.label(
                                            RichText::new("Select the folder where Explorer New Menu Manager will be installed.")
                                                .size(12.0)
                                                .color(muted),
                                        );
                                        ui.add_space(8.0);

                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.install_dir)
                                                    .desired_width((ui.available_width() - 96.0).max(160.0))
                                                    .margin(Margin::symmetric(10, 7)),
                                            );
                                            if ui
                                                .add(
                                                    egui::Button::new(RichText::new("Browse...").size(12.5))
                                                        .corner_radius(CornerRadius::same(6))
                                                        .min_size(Vec2::new(86.0, 32.0)),
                                                )
                                                .clicked()
                                            {
                                                if let Some(folder) = rfd::FileDialog::new()
                                                    .set_parent(frame)
                                                    .set_title("Select Installation Folder")
                                                    .pick_folder()
                                                {
                                                    let chosen = if folder
                                                        .file_name()
                                                        .is_some_and(|n| n.eq_ignore_ascii_case("ExplorerNewMenuManager"))
                                                    {
                                                        folder
                                                    } else {
                                                        folder.join("ExplorerNewMenuManager")
                                                    };
                                                    self.install_dir = chosen.to_string_lossy().to_string();
                                                }
                                            }
                                        });

                                        ui.add_space(4.0);
                                        let size_mb = (APP_PAYLOAD_DEFLATED.len() as f64 * 2.2) / (1024.0 * 1024.0);
                                        ui.label(
                                            RichText::new(format!("Estimated installed size: ~{size_mb:.1} MB"))
                                                .size(11.5)
                                                .color(muted),
                                        );

                                        ui.add_space(10.0);
                                        ui.separator();
                                        ui.add_space(8.0);
                                        ui.label(RichText::new("Options").size(14.0).strong());
                                        ui.checkbox(&mut self.create_start_menu, "Create Start Menu shortcut");
                                        ui.checkbox(&mut self.create_desktop, "Create Desktop shortcut");
                                        ui.checkbox(&mut self.register_apps, "Register in Windows Installed Apps (Add/Remove Programs)");
                                        ui.checkbox(&mut self.launch_after, "Launch app when setup finishes");

                                        if let Some(ref err) = self.status_error {
                                            ui.add_space(10.0);
                                            ui.label(RichText::new(err).color(Color32::from_rgb(235, 95, 95)));
                                        }
                                    }
                                    WizardStep::Installing | WizardStep::Uninstalling => {
                                        let heading = if self.step == WizardStep::Installing {
                                            "Installing..."
                                        } else {
                                            "Uninstalling..."
                                        };
                                        ui.label(RichText::new(heading).size(16.0).strong());
                                        ui.add_space(6.0);
                                        ui.label(RichText::new(&self.progress_status).size(12.5).color(muted));
                                        ui.add_space(10.0);
                                        ui.add(
                                            egui::ProgressBar::new(self.progress)
                                                .fill(accent)
                                                .corner_radius(CornerRadius::same(4))
                                                .animate(true),
                                        );
                                    }
                                    WizardStep::Done => {
                                        ui.label(RichText::new("Installation Complete").size(17.0).strong().color(ok));
                                        ui.add_space(4.0);
                                        ui.label(format!("{APP_NAME} has been installed to:"));
                                        ui.label(RichText::new(&self.install_dir).monospace().size(11.5).color(accent));
                                        ui.add_space(8.0);
                                        for line in &self.log_lines {
                                            ui.label(RichText::new(format!("• {line}")).size(11.5).color(muted));
                                        }
                                    }
                                    WizardStep::UninstallPrompt => {
                                        ui.label(RichText::new("Ready to Uninstall").size(16.0).strong());
                                        ui.add_space(4.0);
                                        ui.label(format!("This will remove {APP_NAME} from:"));
                                        ui.label(RichText::new(&self.install_dir).monospace().size(11.5).color(muted));
                                        ui.add_space(10.0);
                                        ui.checkbox(
                                            &mut self.remove_user_data,
                                            "Also delete saved backups and custom templates",
                                        );
                                        if let Some(ref err) = self.status_error {
                                            ui.add_space(10.0);
                                            ui.label(RichText::new(err).color(Color32::from_rgb(235, 95, 95)));
                                        }
                                    }
                                    WizardStep::UninstallDone => {
                                        ui.label(RichText::new("Uninstalled Successfully").size(17.0).strong().color(ok));
                                        ui.add_space(4.0);
                                        ui.label(format!("{APP_NAME} and its shortcuts have been removed."));
                                    }
                                }
                            });
                    });
            });
    }
}

fn main() -> eframe::Result<()> {
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Explorer New Menu Manager Setup")
        .with_inner_size(Vec2::new(580.0, 520.0))
        .with_min_inner_size(Vec2::new(540.0, 480.0));

    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/app_icon.png")) {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Explorer New Menu Manager Setup",
        options,
        Box::new(|cc| Ok(Box::new(SetupApp::new(cc)))),
    )
}
