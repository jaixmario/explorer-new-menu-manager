use crate::backup::{
    backups_dir, delete_backup, ensure_app_dirs, load_backups, render_reg_file, update_backup,
    user_templates_dir, write_reg_file_utf16le,
};
use crate::explorer::{
    detect_windows_version, is_elevated, notify_shell_associations_changed,
    open_folder_in_explorer, relaunch_as_admin, restart_explorer, windows_prefers_light_theme,
};
use crate::model::{
    AuditEntry, AuditLevel, BackupRecord, ChangePlan, ExtensionConfig, ExtensionEntry,
    ExtensionProfile, RegistryHealth, RegistryScope, TemplateMode, VerificationReport,
    WindowsVersionInfo,
};
use crate::presets::{builtin_presets, find_preset, preset_packs, preset_to_config};
use crate::profile::{entries_to_profile, load_profile, save_profile};
use crate::registry::{
    apply_plan, build_add_plan, build_fix_association_plan, build_remove_plan, build_toggle_plan,
    rollback_backup, scan_all_entries, snapshot_entry_for_export, verify_plan,
};
use crate::validation::{
    find_duplicates, normalize_and_validate_extension, validate_display_name,
};
use chrono::Utc;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Id,
    Layout, Margin, Rect, RichText, Sense, Stroke, Vec2, pos2,
};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

// ---------------------------------------------------------------------------
// WinUI 3 / Windows 11 Fluent Design Tokens
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct FluentPalette {
    is_light: bool,
    /// Mica-like app canvas background
    canvas: Color32,
    /// Left NavigationView pane surface
    sidebar: Color32,
    /// Elevated Layer card surface
    card: Color32,
    /// Subtle hover fill
    card_hover: Color32,
    /// Subtle sunken surface (code blocks, inputs)
    subtle: Color32,
    /// Hairline 1px border
    stroke: Color32,
    /// Stronger control border
    stroke_strong: Color32,
    /// Primary text
    text: Color32,
    /// Secondary muted text
    text_muted: Color32,
    /// WinUI 3 Fluent accent color
    accent: Color32,
    accent_hover: Color32,
    accent_soft: Color32,
    /// Semantic colors
    success: Color32,
    success_bg: Color32,
    warning: Color32,
    warning_bg: Color32,
    danger: Color32,
    danger_bg: Color32,
    info_bg: Color32,
}

impl FluentPalette {
    fn light() -> Self {
        Self {
            is_light: true,
            canvas: Color32::from_rgb(243, 243, 243),
            sidebar: Color32::from_rgb(238, 239, 242),
            card: Color32::from_rgb(255, 255, 255),
            card_hover: Color32::from_rgb(249, 249, 251),
            subtle: Color32::from_rgb(246, 247, 249),
            stroke: Color32::from_rgb(229, 229, 232),
            stroke_strong: Color32::from_rgb(205, 207, 212),
            text: Color32::from_rgb(26, 28, 30),
            text_muted: Color32::from_rgb(97, 100, 106),
            accent: Color32::from_rgb(0, 95, 184),       // WinUI 3 SystemAccentColorLight1
            accent_hover: Color32::from_rgb(0, 108, 209),
            accent_soft: Color32::from_rgba_unmultiplied(0, 95, 184, 24),
            success: Color32::from_rgb(15, 123, 15),
            success_bg: Color32::from_rgb(223, 246, 221),
            warning: Color32::from_rgb(157, 93, 0),
            warning_bg: Color32::from_rgb(255, 244, 206),
            danger: Color32::from_rgb(196, 43, 28),
            danger_bg: Color32::from_rgb(253, 231, 233),
            info_bg: Color32::from_rgb(235, 243, 252),
        }
    }

    fn dark() -> Self {
        Self {
            is_light: false,
            canvas: Color32::from_rgb(32, 32, 32),
            sidebar: Color32::from_rgb(28, 28, 30),
            card: Color32::from_rgb(43, 43, 45),
            card_hover: Color32::from_rgb(51, 51, 54),
            subtle: Color32::from_rgb(36, 36, 39),
            stroke: Color32::from_rgb(58, 58, 62),
            stroke_strong: Color32::from_rgb(80, 80, 86),
            text: Color32::from_rgb(255, 255, 255),
            text_muted: Color32::from_rgb(176, 178, 184),
            accent: Color32::from_rgb(96, 205, 255),     // WinUI 3 SystemAccentColorDark1
            accent_hover: Color32::from_rgb(122, 214, 255),
            accent_soft: Color32::from_rgba_unmultiplied(96, 205, 255, 32),
            success: Color32::from_rgb(108, 203, 95),
            success_bg: Color32::from_rgb(36, 56, 35),
            warning: Color32::from_rgb(252, 225, 0),
            warning_bg: Color32::from_rgb(67, 53, 25),
            danger: Color32::from_rgb(255, 153, 164),
            danger_bg: Color32::from_rgb(68, 39, 38),
            info_bg: Color32::from_rgb(32, 48, 66),
        }
    }

    fn text_on_accent(&self) -> Color32 {
        if self.is_light {
            Color32::WHITE
        } else {
            Color32::from_rgb(12, 16, 20)
        }
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { ((x as f32) + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()), mix(a.a(), b.a()))
}

/// Loads native Windows 11 system fonts (`Segoe UI Variable` / `Segoe UI` and `Cascadia Mono` / `Consolas`).
fn install_windows_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let ui_candidates = [
        r"C:\Windows\Fonts\SegUIVar.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
    ];
    for path in ui_candidates {
        if Path::new(path).is_file() {
            if let Ok(bytes) = std::fs::read(path) {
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

    let mono_candidates = [
        r"C:\Windows\Fonts\CascadiaMono.ttf",
        r"C:\Windows\Fonts\consola.ttf",
    ];
    for path in mono_candidates {
        if Path::new(path).is_file() {
            if let Ok(bytes) = std::fs::read(path) {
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
// App state enums
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Installed,
    AddExtension,
    Backups,
    Profiles,
    Activity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryFilter {
    All,
    Hkcu,
    Hklm,
    Enabled,
    Disabled,
    Managed,
    Issues,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InfoSeverity {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
struct InfoBanner {
    severity: InfoSeverity,
    message: String,
    offer_undo: bool,
}

#[derive(Debug, Clone)]
enum ConfirmAction {
    ApplyPlan {
        plan: ChangePlan,
        reason: String,
    },
    RestartExplorer,
    RestoreBackup(BackupRecord),
    DeleteBackup(String),
    ImportProfile(ExtensionProfile),
    InstallPack {
        name: String,
        configs: Vec<ExtensionConfig>,
    },
}

pub struct ExplorerMenuApp {
    // Environment
    win_info: WindowsVersionInfo,
    is_elevated: bool,
    light_theme: bool,
    theme_applied: bool,

    // Navigation & global state
    page: Page,
    dry_run: bool,
    entries: Vec<ExtensionEntry>,
    backups: Vec<BackupRecord>,
    audit_log: Vec<AuditEntry>,
    banner: Option<InfoBanner>,
    last_verification: Option<(String, VerificationReport)>,

    // Home quick-add state
    quick_ext: String,
    quick_scope: RegistryScope,

    // Installed page state
    search_query: String,
    filter: EntryFilter,
    selected_entry_id: Option<String>,

    // Add / Library page state
    preset_search: String,
    preset_category: String,
    form_extension: String,
    form_display_name: String,
    form_scope: RegistryScope,
    form_template_mode: TemplateMode,
    form_template_content: String,
    form_template_filename: String,
    form_custom_source_path: String,
    form_create_prog_id: bool,
    form_custom_prog_id: String,
    form_item_name: String,
    form_use_inline_content: bool,
    show_advanced_form: bool,
    preview_plan: Option<ChangePlan>,
    preview_error: Option<String>,

    // Profiles page state
    profile_name: String,
    profile_description: String,
    profile_only_managed: bool,
    loaded_profile: Option<ExtensionProfile>,
    loaded_profile_path: Option<String>,

    // Modal confirmation
    confirm_modal: Option<ConfirmAction>,

    // Non-blocking background tasks (keeps UI always responsive)
    egui_ctx: egui::Context,
    bg_tx: Sender<BgEvent>,
    bg_rx: Receiver<BgEvent>,
    is_scanning: bool,
    pending_rescan: bool,
    is_busy: bool,
}

enum BgEvent {
    EntriesLoaded(Result<Vec<ExtensionEntry>, String>),
    ExplorerRestarted(Result<(), String>),
    ElevatedLaunched(Result<(), String>),
}

impl ExplorerMenuApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_windows_fonts(&cc.egui_ctx);

        let win_info = detect_windows_version();
        let elevated = is_elevated();
        let light_theme = windows_prefers_light_theme();
        let _ = ensure_app_dirs();

        let (bg_tx, bg_rx) = mpsc::channel();
        let mut app = Self {
            win_info,
            is_elevated: elevated,
            light_theme,
            theme_applied: false,
            page: Page::Home,
            dry_run: false,
            entries: Vec::new(),
            backups: Vec::new(),
            audit_log: Vec::new(),
            banner: None,
            last_verification: None,
            quick_ext: String::new(),
            quick_scope: RegistryScope::Hkcu,
            search_query: String::new(),
            filter: EntryFilter::All,
            selected_entry_id: None,
            preset_search: String::new(),
            preset_category: "All".to_string(),
            form_extension: String::new(),
            form_display_name: String::new(),
            form_scope: RegistryScope::Hkcu,
            form_template_mode: TemplateMode::NullFile,
            form_template_content: String::new(),
            form_template_filename: String::new(),
            form_custom_source_path: String::new(),
            form_create_prog_id: true,
            form_custom_prog_id: String::new(),
            form_item_name: String::new(),
            form_use_inline_content: true,
            show_advanced_form: false,
            preview_plan: None,
            preview_error: None,
            profile_name: "Developer Extensions".to_string(),
            profile_description: "Custom Explorer New menu extensions".to_string(),
            profile_only_managed: false,
            loaded_profile: None,
            loaded_profile_path: None,
            confirm_modal: None,
            egui_ctx: cc.egui_ctx.clone(),
            bg_tx,
            bg_rx,
            is_scanning: false,
            pending_rescan: false,
            is_busy: false,
        };

        app.log(
            AuditLevel::Info,
            format!(
                "Started on {} {} (Build {}) • {}",
                app.win_info.product_name,
                app.win_info.display_version,
                app.win_info.build_number,
                if app.is_elevated {
                    "Administrator"
                } else {
                    "Standard User"
                }
            ),
        );
        app.reload_entries();
        app.reload_backups();
        app
    }

    fn palette(&self) -> FluentPalette {
        if self.light_theme {
            FluentPalette::light()
        } else {
            FluentPalette::dark()
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        let p = self.palette();
        let mut visuals = if p.is_light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };

        visuals.panel_fill = p.canvas;
        visuals.window_fill = p.card;
        visuals.extreme_bg_color = p.subtle;
        visuals.faint_bg_color = p.card_hover;
        visuals.override_text_color = Some(p.text);

        visuals.selection.bg_fill = p.accent;
        visuals.selection.stroke = Stroke::new(1.0, p.text_on_accent());

        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.window_stroke = Stroke::new(1.0, p.stroke_strong);

        visuals.widgets.noninteractive.bg_fill = p.card;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.stroke);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

        visuals.widgets.inactive.bg_fill = if p.is_light {
            Color32::from_rgb(251, 251, 252)
        } else {
            Color32::from_rgb(52, 52, 55)
        };
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.stroke_strong);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

        visuals.widgets.hovered.bg_fill = p.card_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

        visuals.widgets.active.bg_fill = p.accent_soft;
        visuals.widgets.active.bg_stroke = Stroke::new(1.5, p.accent);
        visuals.widgets.active.corner_radius = CornerRadius::same(6);

        ctx.set_visuals(visuals);

        let mut style = (*ctx.global_style()).clone();
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.scroll.bar_width = 6.0;
        style.spacing.scroll.floating = true;
        style.animation_time = 0.16;
        ctx.set_global_style(style);

        self.theme_applied = true;
    }

    fn log(&mut self, level: AuditLevel, message: impl Into<String>) {
        self.audit_log.insert(
            0,
            AuditEntry {
                timestamp: Utc::now(),
                level,
                message: message.into(),
            },
        );
        if self.audit_log.len() > 250 {
            self.audit_log.truncate(250);
        }
    }

    fn notify(&mut self, severity: InfoSeverity, message: impl Into<String>, offer_undo: bool) {
        self.banner = Some(InfoBanner {
            severity,
            message: message.into(),
            offer_undo,
        });
    }

    fn reload_entries(&mut self) {
        if self.is_scanning {
            // Do not drop reload requests made while a scan is in flight
            self.pending_rescan = true;
            return;
        }
        self.pending_rescan = false;
        self.is_scanning = true;
        let tx = self.bg_tx.clone();
        let ctx = self.egui_ctx.clone();
        std::thread::spawn(move || {
            let res = scan_all_entries().map_err(|e| e.to_string());
            let _ = tx.send(BgEvent::EntriesLoaded(res));
            ctx.request_repaint();
        });
    }

    fn start_restart_explorer(&mut self, ctx: egui::Context) {
        if self.is_busy {
            return;
        }
        self.is_busy = true;
        self.notify(InfoSeverity::Info, "Restarting Windows Explorer...", false);
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = restart_explorer().map_err(|e| e.to_string());
            let _ = tx.send(BgEvent::ExplorerRestarted(res));
            ctx.request_repaint();
        });
    }

    fn start_elevate(&mut self, ctx: egui::Context) {
        if self.is_busy {
            return;
        }
        self.is_busy = true;
        self.notify(InfoSeverity::Info, "Waiting for administrator prompt...", false);
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = relaunch_as_admin().map_err(|e| e.to_string());
            let _ = tx.send(BgEvent::ElevatedLaunched(res));
            ctx.request_repaint();
        });
    }

    fn poll_bg_events(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        while let Ok(ev) = self.bg_rx.try_recv() {
            events.push(ev);
        }
        if self.is_scanning || self.is_busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        for ev in events {
            match ev {
                BgEvent::EntriesLoaded(res) => {
                    self.is_scanning = false;
                    match res {
                        Ok(entries) => {
                            let n = entries.len();
                            self.entries = entries;
                            self.log(AuditLevel::Info, format!("Scanned registry: {n} ShellNew entries."));
                        }
                        Err(e) => {
                            self.log(AuditLevel::Error, format!("Scan failed: {e}"));
                            self.notify(InfoSeverity::Error, format!("Scan failed: {e}"), false);
                        }
                    }
                    // Immediately re-scan if another change finished during the previous scan
                    if self.pending_rescan {
                        self.reload_entries();
                    }
                }
                BgEvent::ExplorerRestarted(res) => {
                    self.is_busy = false;
                    match res {
                        Ok(()) => {
                            self.log(AuditLevel::Success, "Explorer restarted.");
                            self.notify(InfoSeverity::Success, "Windows Explorer restarted.", false);
                        }
                        Err(e) => {
                            self.notify(InfoSeverity::Error, format!("Restart failed: {e}"), false);
                        }
                    }
                }
                BgEvent::ElevatedLaunched(res) => {
                    self.is_busy = false;
                    match res {
                        Ok(()) => self.notify(InfoSeverity::Info, "Launched elevated window.", false),
                        Err(e) => self.notify(InfoSeverity::Error, e, false),
                    }
                }
            }
        }
    }

    fn reload_backups(&mut self) {
        if let Ok(records) = load_backups() {
            self.backups = records;
        }
    }

    // -----------------------------------------------------------------------
    // Custom WinUI 3 Widgets
    // -----------------------------------------------------------------------

    fn card_frame(p: FluentPalette) -> egui::Frame {
        egui::Frame::new()
            .fill(p.card)
            .stroke(Stroke::new(1.0, p.stroke))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(14))
    }

    fn card(&self, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
        Self::card_frame(self.palette()).show(ui, add);
    }

    /// Compact fixed-height WinUI 3 status pill (never stretches vertically inside tall rows).
    fn badge(&self, ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
        let font = egui::FontId::proportional(11.0);
        let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), fg);
        let pad_x = 8.0;
        let height = 22.0;
        let min_w = if text.len() <= 2 { 34.0 } else { 0.0 };
        let size = Vec2::new((galley.size().x + pad_x * 2.0).max(min_w), height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        if ui.is_rect_visible(rect) {
            ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                font,
                fg,
            );
        }
    }

    /// Smooth animated Windows 11 ToggleSwitch.
    fn toggle_switch(&self, ui: &mut egui::Ui, id: Id, on: bool) -> egui::Response {
        let p = self.palette();
        let desired = Vec2::new(40.0, 20.0);
        let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
        let t = ui.ctx().animate_bool_with_time(id, on, 0.14);
        let h = ui.ctx().animate_bool_with_time(id.with("hov"), response.hovered(), 0.10);

        if ui.is_rect_visible(rect) {
            let radius = rect.height() * 0.5;
            let off_fill = if p.is_light {
                lerp_color(Color32::from_rgb(245, 245, 247), Color32::from_rgb(235, 236, 240), h)
            } else {
                lerp_color(Color32::from_rgb(48, 48, 52), Color32::from_rgb(60, 60, 65), h)
            };
            let on_fill = lerp_color(p.accent, p.accent_hover, h);
            let fill = lerp_color(off_fill, on_fill, t);

            let stroke_color = lerp_color(p.text_muted, p.accent, t);
            ui.painter()
                .rect(rect, CornerRadius::same(radius as u8), fill, Stroke::new(1.0, stroke_color), egui::StrokeKind::Inside);

            let thumb_r = if response.is_pointer_button_down_on() {
                7.0
            } else {
                6.2 + h * 0.5
            };
            let min_x = rect.left() + radius;
            let max_x = rect.right() - radius;
            let thumb_x = egui::lerp(min_x..=max_x, t);
            let thumb_color = lerp_color(
                if p.is_light { Color32::from_rgb(90, 94, 102) } else { Color32::from_rgb(200, 202, 208) },
                p.text_on_accent(),
                t,
            );
            ui.painter()
                .circle_filled(pos2(thumb_x, rect.center().y), thumb_r, thumb_color);
        }

        response
    }

    fn primary_button(&self, ui: &mut egui::Ui, label: &str) -> egui::Response {
        let p = self.palette();
        let btn = egui::Button::new(
            RichText::new(label)
                .size(12.5)
                .strong()
                .color(p.text_on_accent()),
        )
        .fill(p.accent)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(76.0, 30.0));
        ui.add(btn)
    }

    fn secondary_button(&self, ui: &mut egui::Ui, label: &str) -> egui::Response {
        let p = self.palette();
        let btn = egui::Button::new(RichText::new(label).size(12.5).color(p.text))
            .fill(if p.is_light {
                Color32::from_rgb(251, 251, 252)
            } else {
                Color32::from_rgb(52, 52, 56)
            })
            .stroke(Stroke::new(1.0, p.stroke_strong))
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(72.0, 30.0));
        ui.add(btn)
    }

    fn row_button(&self, ui: &mut egui::Ui, label: &str, text_color: Option<Color32>) -> egui::Response {
        let p = self.palette();
        let fg = text_color.unwrap_or(p.text);
        let btn = egui::Button::new(RichText::new(label).size(12.0).color(fg))
            .fill(if p.is_light {
                Color32::from_rgb(251, 251, 252)
            } else {
                Color32::from_rgb(52, 52, 56)
            })
            .stroke(Stroke::new(1.0, p.stroke_strong))
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(68.0, 28.0));
        ui.add(btn)
    }

    fn tinted_row_button(&self, ui: &mut egui::Ui, label: &str, bg: Color32, fg: Color32) -> egui::Response {
        let btn = egui::Button::new(RichText::new(label).size(12.0).strong().color(fg))
            .fill(bg)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(68.0, 28.0));
        ui.add(btn)
    }

    /// Razor-sharp vector `+` logo icon, mathematically centered inside its rounded square.
    fn draw_app_icon(&self, ui: &mut egui::Ui, size: f32) {
        let p = self.palette();
        let (icon_rect, _) = ui.allocate_exact_size(Vec2::new(size, size), Sense::hover());
        ui.painter().rect_filled(icon_rect, CornerRadius::same(7), p.accent);
        let c = icon_rect.center();
        let half = size * 0.24;
        let thickness = (size * 0.08).max(2.0);
        let fg = p.text_on_accent();
        ui.painter().rect_filled(
            Rect::from_center_size(c, Vec2::new(half * 2.0, thickness)),
            CornerRadius::same(1),
            fg,
        );
        ui.painter().rect_filled(
            Rect::from_center_size(c, Vec2::new(thickness, half * 2.0)),
            CornerRadius::same(1),
            fg,
        );
    }

    /// WinUI 3 NavigationViewItem with animated left accent indicator bar.
    fn nav_item(
        &self,
        ui: &mut egui::Ui,
        id: Id,
        label: &str,
        badge: Option<String>,
        selected: bool,
    ) -> bool {
        let p = self.palette();
        let desired = Vec2::new(ui.available_width(), 34.0);
        let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

        let sel_t = ui.ctx().animate_bool_with_time(id.with("sel"), selected, 0.14);
        let hov_t = ui.ctx().animate_bool_with_time(id.with("hov"), resp.hovered(), 0.10);

        if ui.is_rect_visible(rect) {
            let bg_alpha = (sel_t * 0.08 + hov_t * 0.045).clamp(0.0, 0.16);
            if bg_alpha > 0.005 {
                let base = if p.is_light { Color32::BLACK } else { Color32::WHITE };
                let fill = Color32::from_rgba_unmultiplied(
                    base.r(),
                    base.g(),
                    base.b(),
                    (bg_alpha * 255.0) as u8,
                );
                ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
            }

            // Iconic WinUI 3 left accent pill indicator
            if sel_t > 0.02 {
                let pill_h = 16.0 * sel_t;
                let pill = Rect::from_center_size(
                    pos2(rect.left() + 3.0, rect.center().y),
                    Vec2::new(3.0, pill_h),
                );
                ui.painter().rect_filled(pill, CornerRadius::same(2), p.accent);
            }

            let text_color = if selected {
                p.text
            } else {
                lerp_color(p.text_muted, p.text, hov_t)
            };
            ui.painter().text(
                pos2(rect.left() + 14.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(13.5),
                text_color,
            );

            if let Some(b) = badge {
                ui.painter().text(
                    pos2(rect.right() - 10.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    b,
                    egui::FontId::proportional(11.5),
                    if selected { p.accent } else { p.text_muted },
                );
            }
        }

        resp.clicked()
    }

    fn info_bar(&mut self, ui: &mut egui::Ui) {
        let Some(banner) = self.banner.clone() else {
            return;
        };
        let p = self.palette();
        let (bg, stripe, tag) = match banner.severity {
            InfoSeverity::Info => (p.info_bg, p.accent, "Info"),
            InfoSeverity::Success => (p.success_bg, p.success, "Done"),
            InfoSeverity::Warning => (p.warning_bg, p.warning, "Note"),
            InfoSeverity::Error => (p.danger_bg, p.danger, "Error"),
        };

        egui::Frame::new()
            .fill(bg)
            .stroke(Stroke::new(1.0, stripe.gamma_multiply(0.45)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    self.badge(ui, tag, stripe, p.text_on_accent());
                    ui.label(RichText::new(&banner.message).size(12.5).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.row_button(ui, "Dismiss", None).clicked() {
                            self.banner = None;
                        }
                        if banner.offer_undo && self.backups.iter().any(|b| !b.undone) {
                            if self.row_button(ui, "Undo", None).clicked() {
                                self.undo_last_change();
                            }
                        }
                    });
                });
            });
        ui.add_space(10.0);
    }

    // -----------------------------------------------------------------------
    // Actions & helpers
    // -----------------------------------------------------------------------

    fn current_form_config(&self) -> ExtensionConfig {
        let source = if self.form_template_mode == TemplateMode::FileName
            && !self.form_use_inline_content
            && !self.form_custom_source_path.trim().is_empty()
        {
            Some(self.form_custom_source_path.trim().to_string())
        } else {
            None
        };
        let content = if self.form_template_mode == TemplateMode::FileName
            && self.form_use_inline_content
        {
            Some(self.form_template_content.clone())
        } else {
            None
        };
        let filename = (!self.form_template_filename.trim().is_empty())
            .then(|| self.form_template_filename.trim().to_string());
        let custom_prog_id = (!self.form_custom_prog_id.trim().is_empty())
            .then(|| self.form_custom_prog_id.trim().to_string());
        let item_name = (!self.form_item_name.trim().is_empty())
            .then(|| self.form_item_name.trim().to_string());

        ExtensionConfig {
            extension: self.form_extension.clone(),
            display_name: self.form_display_name.clone(),
            scope: self.form_scope,
            template_mode: self.form_template_mode,
            template_content: content,
            custom_template_source: source,
            template_filename: filename,
            create_prog_id_if_missing: self.form_create_prog_id,
            custom_prog_id,
            item_name,
            allow_overwrite: false,
        }
    }

    fn refresh_preview_plan(&mut self) {
        if self.form_extension.trim().is_empty() || self.form_display_name.trim().is_empty() {
            self.preview_plan = None;
            self.preview_error = None;
            return;
        }
        match build_add_plan(&self.current_form_config()) {
            Ok(plan) => {
                self.preview_plan = Some(plan);
                self.preview_error = None;
            }
            Err(e) => {
                self.preview_plan = None;
                self.preview_error = Some(e.to_string());
            }
        }
    }

    fn load_preset_into_form(&mut self, ext: &str) {
        if let Some(p) = find_preset(ext) {
            let cfg = preset_to_config(p, self.form_scope);
            self.form_extension = cfg.extension;
            self.form_display_name = cfg.display_name;
            self.form_template_mode = cfg.template_mode;
            self.form_template_filename = cfg.template_filename.unwrap_or_default();
            self.form_template_content = p.starter_content.to_string();
            self.form_use_inline_content = true;
            self.form_custom_source_path.clear();
            self.form_create_prog_id = true;
            self.form_custom_prog_id.clear();
            self.form_item_name.clear();
            self.refresh_preview_plan();
        }
    }

    fn quick_add_extension(&mut self, raw_ext: &str, scope: RegistryScope) {
        let norm = match normalize_and_validate_extension(raw_ext) {
            Ok(n) => n,
            Err(e) => {
                self.notify(InfoSeverity::Error, e.to_string(), false);
                return;
            }
        };

        let cfg = if let Some(preset) = find_preset(&norm) {
            preset_to_config(preset, scope)
        } else {
            ExtensionConfig {
                extension: norm.clone(),
                display_name: format!("{} File", norm.trim_start_matches('.').to_uppercase()),
                scope,
                template_mode: TemplateMode::NullFile,
                template_content: None,
                custom_template_source: None,
                template_filename: None,
                create_prog_id_if_missing: true,
                custom_prog_id: None,
                item_name: None,
                allow_overwrite: false,
            }
        };

        match build_add_plan(&cfg) {
            Ok(plan) => {
                if plan.has_overwrites || (plan.requires_admin && !self.is_elevated) {
                    self.confirm_modal = Some(ConfirmAction::ApplyPlan {
                        plan,
                        reason: format!("Review changes before adding {norm}."),
                    });
                } else {
                    self.execute_plan_now(plan);
                }
            }
            Err(e) => self.notify(InfoSeverity::Error, e.to_string(), false),
        }
    }

    /// Applies multiple plans cleanly, then notifies Explorer & rescans once AFTER all writes finish.
    fn execute_plans_batch(&mut self, plans: Vec<ChangePlan>, label: &str) {
        if plans.is_empty() {
            return;
        }
        let mut applied = 0usize;
        let mut failed = 0usize;

        for plan in plans {
            if plan.requires_admin && !self.is_elevated && !self.dry_run {
                self.log(
                    AuditLevel::Warning,
                    format!("Skipped '{}': administrator privileges required for HKLM.", plan.title),
                );
                failed += 1;
                continue;
            }
            if self.dry_run {
                self.log(
                    AuditLevel::DryRun,
                    format!("[DRY-RUN] {} ({} operations).", plan.title, plan.operations.len()),
                );
                applied += 1;
                continue;
            }
            match apply_plan(&plan, false, self.is_elevated) {
                Ok(Some(backup)) => {
                    let report = verify_plan(&plan);
                    if report.passed {
                        self.log(
                            AuditLevel::Success,
                            format!("Applied & verified '{}' (backup {}).", plan.title, backup.id),
                        );
                    } else {
                        self.log(
                            AuditLevel::Warning,
                            format!("Applied '{}' with verification warnings.", plan.title),
                        );
                    }
                    self.last_verification = Some((plan.title.clone(), report));
                    applied += 1;
                }
                Ok(None) => {}
                Err(e) => {
                    self.log(AuditLevel::Error, format!("Failed '{}': {e}", plan.title));
                    failed += 1;
                }
            }
        }

        if self.dry_run {
            self.notify(
                InfoSeverity::Info,
                format!("Dry-run simulated {applied} item(s) for {label}."),
                false,
            );
            return;
        }

        if applied > 0 {
            notify_shell_associations_changed();
            self.reload_backups();
            // Always run a fresh scan after the entire batch finishes writing
            self.reload_entries();
            let msg = if failed > 0 {
                format!("Added {applied} item(s) from {label} ({failed} skipped/failed).")
            } else {
                format!("Added {applied} item(s) from {label} — Installed list updated.")
            };
            self.notify(
                if failed > 0 {
                    InfoSeverity::Warning
                } else {
                    InfoSeverity::Success
                },
                msg,
                true,
            );
        } else if failed > 0 {
            self.notify(
                InfoSeverity::Error,
                format!("Could not apply {label} ({failed} failed). Check Activity Log."),
                false,
            );
        }
    }

    fn execute_plan_now(&mut self, plan: ChangePlan) {
        if plan.requires_admin && !self.is_elevated && !self.dry_run {
            self.notify(
                InfoSeverity::Warning,
                "Administrator access is required for HKLM. Click 'Elevate' in the sidebar.",
                false,
            );
            return;
        }

        if self.dry_run {
            self.log(
                AuditLevel::DryRun,
                format!(
                    "[DRY-RUN] {} ({} operations simulated, nothing written).",
                    plan.title,
                    plan.operations.len()
                ),
            );
            for op in &plan.operations {
                self.log(AuditLevel::DryRun, format!("  {}", op.summary()));
            }
            self.notify(
                InfoSeverity::Info,
                format!("Dry-run complete for '{}' — no changes made.", plan.title),
                false,
            );
            return;
        }

        match apply_plan(&plan, false, self.is_elevated) {
            Ok(Some(backup)) => {
                let report = verify_plan(&plan);
                let ok = report.passed;
                self.last_verification = Some((plan.title.clone(), report));
                notify_shell_associations_changed();

                if ok {
                    self.log(
                        AuditLevel::Success,
                        format!("Applied & verified '{}' (backup {}).", plan.title, backup.id),
                    );
                    self.notify(
                        InfoSeverity::Success,
                        format!("{} — verified and refreshed.", plan.title),
                        true,
                    );
                } else {
                    self.log(
                        AuditLevel::Warning,
                        format!("Applied '{}' with verification warnings.", plan.title),
                    );
                    self.notify(
                        InfoSeverity::Warning,
                        format!("Applied '{}' with verification warnings. Check Activity log.", plan.title),
                        true,
                    );
                }
                self.reload_entries();
                self.reload_backups();
                self.refresh_preview_plan();
            }
            Ok(None) => {}
            Err(e) => {
                self.log(AuditLevel::Error, format!("Failed '{}': {e}", plan.title));
                self.notify(InfoSeverity::Error, format!("Failed: {e}"), false);
                self.reload_backups();
            }
        }
    }

    fn undo_last_change(&mut self) {
        let Some(latest) = self.backups.iter().find(|b| !b.undone).cloned() else {
            self.notify(InfoSeverity::Info, "Nothing left to undo.", false);
            return;
        };
        if self.dry_run {
            self.log(AuditLevel::DryRun, format!("[DRY-RUN] Would undo '{}'.", latest.description));
            self.notify(InfoSeverity::Info, format!("Dry-run: would undo '{}'.", latest.description), false);
            return;
        }
        self.restore_backup_now(&latest, true);
    }

    fn restore_backup_now(&mut self, backup: &BackupRecord, mark_undone: bool) {
        let needs_admin = backup.scope == Some(RegistryScope::Hklm)
            || backup.snapshots.iter().any(|s| s.scope == RegistryScope::Hklm);
        if needs_admin && !self.is_elevated {
            self.notify(InfoSeverity::Warning, "Administrator privileges required to restore an HKLM backup.", false);
            return;
        }
        match rollback_backup(backup) {
            Ok(()) => {
                if mark_undone {
                    let mut updated = backup.clone();
                    updated.undone = true;
                    let _ = update_backup(&updated);
                }
                notify_shell_associations_changed();
                self.log(AuditLevel::Success, format!("Restored '{}'.", backup.description));
                self.notify(InfoSeverity::Success, format!("Restored '{}'.", backup.description), false);
                self.reload_entries();
                self.reload_backups();
            }
            Err(e) => {
                self.log(AuditLevel::Error, format!("Restore failed: {e}"));
                self.notify(InfoSeverity::Error, format!("Restore failed: {e}"), false);
            }
        }
    }

    fn export_entry_reg(&mut self, entry: &ExtensionEntry) {
        let default_name = format!(
            "ShellNew_{}_{}.reg",
            entry.extension.trim_start_matches('.'),
            entry.scope.short_label()
        );
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export Registry Entry (.reg)")
            .set_file_name(&default_name)
            .add_filter("Windows Registry File", &["reg"])
            .save_file()
        {
            match snapshot_entry_for_export(entry)
                .and_then(|snaps| write_reg_file_utf16le(&path, &render_reg_file(&snaps)))
            {
                Ok(()) => {
                    self.log(AuditLevel::Success, format!("Exported {} to {}", entry.extension, path.display()));
                    self.notify(InfoSeverity::Success, format!("Exported to {}", path.display()), false);
                }
                Err(e) => self.notify(InfoSeverity::Error, format!("Export failed: {e}"), false),
            }
        }
    }

    fn export_backup_reg(&mut self, backup: &BackupRecord) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export Backup (.reg)")
            .set_file_name(&format!("backup_{}.reg", backup.id))
            .add_filter("Windows Registry File", &["reg"])
            .save_file()
        {
            match write_reg_file_utf16le(&path, &render_reg_file(&backup.snapshots)) {
                Ok(()) => self.notify(InfoSeverity::Success, format!("Saved {}", path.display()), false),
                Err(e) => self.notify(InfoSeverity::Error, format!("Export failed: {e}"), false),
            }
        }
    }

    fn export_all_entries_reg(&mut self, only_managed: bool) {
        let selected: Vec<ExtensionEntry> = self
            .entries
            .iter()
            .filter(|e| !only_managed || e.managed_by_app)
            .cloned()
            .collect();
        if selected.is_empty() {
            self.notify(InfoSeverity::Warning, "No matching entries to export.", false);
            return;
        }
        let default_name = if only_managed {
            "ENMM_Managed.reg"
        } else {
            "ENMM_All_ShellNew.reg"
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export Registry Entries (.reg)")
            .set_file_name(default_name)
            .add_filter("Windows Registry File", &["reg"])
            .save_file()
        {
            let mut snaps = Vec::new();
            for entry in &selected {
                if let Ok(mut s) = snapshot_entry_for_export(entry) {
                    snaps.append(&mut s);
                }
            }
            match write_reg_file_utf16le(&path, &render_reg_file(&snaps)) {
                Ok(()) => self.notify(
                    InfoSeverity::Success,
                    format!("Exported {} entries to {}", selected.len(), path.display()),
                    false,
                ),
                Err(e) => self.notify(InfoSeverity::Error, format!("Export failed: {e}"), false),
            }
        }
    }

    fn filtered_entries(&self) -> Vec<ExtensionEntry> {
        let q = self.search_query.trim().to_lowercase();
        let mut list: Vec<ExtensionEntry> = self
            .entries
            .iter()
            .filter(|e| match self.filter {
                EntryFilter::All => true,
                EntryFilter::Hkcu => e.scope == RegistryScope::Hkcu,
                EntryFilter::Hklm => e.scope == RegistryScope::Hklm,
                EntryFilter::Enabled => e.enabled,
                EntryFilter::Disabled => !e.enabled,
                EntryFilter::Managed => e.managed_by_app,
                EntryFilter::Issues => !matches!(e.health, RegistryHealth::Healthy | RegistryHealth::Disabled),
            })
            .filter(|e| {
                q.is_empty()
                    || e.extension.to_lowercase().contains(&q)
                    || e.display_name.to_lowercase().contains(&q)
                    || e.prog_id.as_deref().unwrap_or("").to_lowercase().contains(&q)
            })
            .cloned()
            .collect();
        list.sort_by(|a, b| a.extension.cmp(&b.extension).then_with(|| a.scope.cmp(&b.scope)));
        list
    }

    // -----------------------------------------------------------------------
    // Sidebar (WinUI 3 NavigationView)
    // -----------------------------------------------------------------------

    fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        egui::Panel::left("nav_view")
            .exact_size(228.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(p.sidebar)
                    .stroke(Stroke::new(1.0, p.stroke))
                    .inner_margin(Margin::symmetric(12, 16)),
            )
            .show(ui, |ui| {
                // Brand header (vector-centered `+` icon!)
                ui.horizontal(|ui| {
                    self.draw_app_icon(ui, 32.0);
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new("New Menu").size(14.5).strong());
                        let ver = if self.win_info.is_windows_11 {
                            format!("Windows 11 • {}", self.win_info.build_number)
                        } else {
                            format!("Windows 10 • {}", self.win_info.build_number)
                        };
                        ui.label(RichText::new(ver).size(10.5).color(p.text_muted));
                    });
                });

                ui.add_space(16.0);

                // Primary navigation
                let issues_count = self
                    .entries
                    .iter()
                    .filter(|e| !matches!(e.health, RegistryHealth::Healthy | RegistryHealth::Disabled))
                    .count();
                let nav_items: [(Page, &str, Option<String>); 6] = [
                    (Page::Home, "Home", None),
                    (
                        Page::Installed,
                        "Installed",
                        Some(if issues_count > 0 {
                            format!("{} (!{issues_count})", self.entries.len())
                        } else {
                            self.entries.len().to_string()
                        }),
                    ),
                    (
                        Page::AddExtension,
                        "Add & Library",
                        Some(builtin_presets().len().to_string()),
                    ),
                    (
                        Page::Backups,
                        "Backups & Undo",
                        (!self.backups.is_empty()).then(|| self.backups.len().to_string()),
                    ),
                    (Page::Profiles, "Profiles & Export", None),
                    (
                        Page::Activity,
                        "Activity Log",
                        (!self.audit_log.is_empty()).then(|| self.audit_log.len().to_string()),
                    ),
                ];

                for (page, label, badge) in nav_items {
                    if self.nav_item(ui, Id::unique(("nav", label)), label, badge, self.page == page) {
                        self.page = page;
                    }
                    ui.add_space(2.0);
                }

                // Push utility controls to bottom
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    // Privilege pill — full width
                    egui::Frame::new()
                        .fill(p.card)
                        .stroke(Stroke::new(1.0, p.stroke))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                if self.is_elevated {
                                    self.badge(ui, "Admin", p.success_bg, p.success);
                                    ui.label(RichText::new("Full access").size(11.5).color(p.text_muted));
                                } else {
                                    ui.label(RichText::new("Standard").size(11.5).strong());
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if self.row_button(ui, "Elevate", Some(p.accent)).clicked() {
                                            let ctx = ui.ctx().clone();
                                            self.start_elevate(ctx);
                                        }
                                    });
                                }
                            });
                        });

                    ui.add_space(8.0);

                    // Quick Explorer controls — exact equal halves, uniform height
                    let half_w = (ui.available_width() - 8.0) * 0.5;
                    ui.horizontal(|ui| {
                        let refresh_btn = egui::Button::new(RichText::new("Refresh").size(12.5))
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(half_w, 30.0));
                        if ui
                            .add(refresh_btn)
                            .on_hover_text("Rescan registry & notify Explorer")
                            .clicked()
                        {
                            notify_shell_associations_changed();
                            self.reload_entries();
                            self.notify(InfoSeverity::Success, "Explorer refreshed.", false);
                        }
                        let restart_btn = egui::Button::new(RichText::new("Restart").size(12.5))
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(half_w, 30.0));
                        if ui
                            .add(restart_btn)
                            .on_hover_text("Restart Windows Explorer to reload New menu")
                            .clicked()
                        {
                            self.confirm_modal = Some(ConfirmAction::RestartExplorer);
                        }
                    });

                    ui.add_space(6.0);

                    // Theme switch row
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Dark mode").size(12.0).color(p.text_muted));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.toggle_switch(ui, Id::unique("theme_sw"), !self.light_theme).clicked() {
                                self.light_theme = !self.light_theme;
                                self.theme_applied = false;
                            }
                        });
                    });

                    ui.add_space(4.0);

                    // Dry-Run switch row
                    ui.horizontal(|ui| {
                        let lbl = if self.dry_run {
                            RichText::new("Dry-Run ON").size(12.0).strong().color(p.warning)
                        } else {
                            RichText::new("Dry-Run mode").size(12.0).color(p.text_muted)
                        };
                        ui.label(lbl);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.toggle_switch(ui, Id::unique("dry_run_sw"), self.dry_run).clicked() {
                                self.dry_run = !self.dry_run;
                            }
                        });
                    });

                    ui.separator();
                });
            });
    }

    // -----------------------------------------------------------------------
    // Page 1: Home (Overview + Quick Add + One-Click Starter Packs)
    // -----------------------------------------------------------------------

    fn render_home(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();

        ui.label(RichText::new("Home").size(26.0).strong());
        ui.label(
            RichText::new("Add or manage items in File Explorer's right-click → New menu in seconds.")
                .size(13.0)
                .color(p.text_muted),
        );
        ui.add_space(14.0);

        self.info_bar(ui);

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Summary metrics row
                let total = self.entries.len();
                let enabled = self.entries.iter().filter(|e| e.enabled).count();
                let managed = self.entries.iter().filter(|e| e.managed_by_app).count();
                let issues = self
                    .entries
                    .iter()
                    .filter(|e| !matches!(e.health, RegistryHealth::Healthy | RegistryHealth::Disabled))
                    .count();

                ui.columns(4, |cols| {
                    let cards = [
                        (enabled.to_string(), "Active in New Menu", p.accent),
                        (total.to_string(), "Total Detected", p.text),
                        (managed.to_string(), "Added by This App", p.success),
                        (
                            issues.to_string(),
                            "Needs Attention",
                            if issues > 0 { p.warning } else { p.text_muted },
                        ),
                    ];
                    for (i, (val, label, col)) in cards.into_iter().enumerate() {
                        cols[i].add_space(0.0);
                        egui::Frame::new()
                            .fill(p.card)
                            .stroke(Stroke::new(1.0, p.stroke))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(16, 12))
                            .show(&mut cols[i], |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(val).size(26.0).strong().color(col));
                                ui.label(RichText::new(label).size(12.0).color(p.text_muted));
                            });
                    }
                });

                ui.add_space(16.0);

                // Quick-Add Bar
                Self::card_frame(p).show(ui, |ui| {
                    ui.label(RichText::new("Quick Add").size(15.5).strong());
                    ui.label(
                        RichText::new("Type any file extension (e.g. .py, .sql, .rs, .md) and click Add. Built-in presets include starter templates automatically.")
                            .size(12.0)
                            .color(p.text_muted),
                    );
                    ui.add_space(10.0);

                    let mut trigger_add = false;
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.quick_ext)
                                .hint_text(".py, .sql, .ts, .toml...")
                                .desired_width(240.0)
                                .margin(Margin::symmetric(10, 7)),
                        );
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            trigger_add = true;
                        }

                        ui.selectable_value(&mut self.quick_scope, RegistryScope::Hkcu, "Current User (HKCU)");
                        ui.selectable_value(&mut self.quick_scope, RegistryScope::Hklm, "All Users (HKLM)");

                        if self.primary_button(ui, "Add to New Menu").clicked() {
                            trigger_add = true;
                        }
                        if self.secondary_button(ui, "Customize...").clicked() {
                            if !self.quick_ext.trim().is_empty() {
                                if find_preset(&self.quick_ext).is_some() {
                                    self.form_scope = self.quick_scope;
                                    self.load_preset_into_form(&self.quick_ext.clone());
                                } else {
                                    self.form_extension = self.quick_ext.clone();
                                    self.form_scope = self.quick_scope;
                                    let body = self.quick_ext.trim().trim_start_matches('.').to_uppercase();
                                    self.form_display_name = format!("{body} File");
                                    self.refresh_preview_plan();
                                }
                            }
                            self.page = Page::AddExtension;
                        }
                    });

                    if trigger_add {
                        let ext = self.quick_ext.clone();
                        let scope = self.quick_scope;
                        self.quick_add_extension(&ext, scope);
                        self.quick_ext.clear();
                    }
                });

                ui.add_space(16.0);

                // Starter Packs
                ui.horizontal(|ui| {
                    ui.label(RichText::new("One-Click Starter Packs").size(16.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new("Adds only extensions you don't already have")
                                .size(11.5)
                                .color(p.text_muted),
                        );
                    });
                });
                ui.add_space(6.0);

                let packs = preset_packs();
                for row in packs.chunks(2) {
                    ui.columns(2, |cols| {
                        for (i, pack) in row.iter().enumerate() {
                            let missing: Vec<&'static str> = pack
                                .extensions
                                .iter()
                                .copied()
                                .filter(|ext| {
                                    let (same, _) = find_duplicates(&self.entries, ext, self.quick_scope);
                                    same.is_empty()
                                })
                                .collect();

                            egui::Frame::new()
                                .fill(p.card)
                                .stroke(Stroke::new(1.0, p.stroke))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(14))
                                .show(&mut cols[i], |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(pack.name).size(14.5).strong());
                                            ui.label(RichText::new(pack.description).size(11.5).color(p.text_muted));
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if missing.is_empty() {
                                                self.badge(ui, "All Added", p.success_bg, p.success);
                                            } else if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(format!("Add {} new", missing.len()))
                                                            .size(12.0)
                                                            .strong()
                                                            .color(p.accent),
                                                    )
                                                    .fill(p.accent_soft)
                                                    .stroke(Stroke::NONE)
                                                    .corner_radius(CornerRadius::same(6)),
                                                )
                                                .clicked()
                                            {
                                                let configs: Vec<ExtensionConfig> = missing
                                                    .iter()
                                                    .filter_map(|e| find_preset(e))
                                                    .map(|pr| preset_to_config(pr, self.quick_scope))
                                                    .collect();
                                                self.confirm_modal = Some(ConfirmAction::InstallPack {
                                                    name: pack.name.to_string(),
                                                    configs,
                                                });
                                            }
                                        });
                                    });
                                });
                        }
                    });
                    ui.add_space(8.0);
                }

                // Helpful Undo / Issues nudge
                if issues > 0 {
                    ui.add_space(6.0);
                    Self::card_frame(p).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{issues} installed entry(s) may be hidden on Windows 11 due to a missing file association."
                                ))
                                .size(12.5)
                                .color(p.warning),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if self.row_button(ui, "Review & Fix", None).clicked() {
                                    self.filter = EntryFilter::Issues;
                                    self.page = Page::Installed;
                                }
                            });
                        });
                    });
                }
            });
    }

    // -----------------------------------------------------------------------
    // Page 2: Installed Entries (Clean cards + animated ToggleSwitch + Fix)
    // -----------------------------------------------------------------------

    fn render_installed(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();

        // Optional right Inspector panel
        let selected_entry = self
            .selected_entry_id
            .as_ref()
            .and_then(|id| self.entries.iter().find(|e| e.unique_id() == *id).cloned());

        if let Some(entry) = selected_entry {
            egui::Panel::right("entry_inspector")
                .default_size(320.0)
                .min_size(270.0)
                .frame(
                    egui::Frame::new()
                        .fill(p.card)
                        .stroke(Stroke::new(1.0, p.stroke))
                        .inner_margin(Margin::same(16)),
                )
                .show(ui, |ui| {
                    self.render_inspector(ui, &entry);
                });
        }

        ui.label(RichText::new("Installed").size(26.0).strong());
        ui.label(
            RichText::new("Toggle items on/off instantly, fix Windows 11 warnings, or inspect registry details.")
                .size(13.0)
                .color(p.text_muted),
        );
        ui.add_space(10.0);

        self.info_bar(ui);

        // Search & Filter pills
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Search extension or name...")
                    .desired_width(240.0)
                    .margin(Margin::symmetric(10, 6)),
            );
            if !self.search_query.is_empty() && self.row_button(ui, "Clear", None).clicked() {
                self.search_query.clear();
            }
            ui.add_space(4.0);

            let filters = [
                (EntryFilter::All, "All"),
                (EntryFilter::Enabled, "On"),
                (EntryFilter::Disabled, "Off"),
                (EntryFilter::Managed, "Added by App"),
                (EntryFilter::Hkcu, "HKCU"),
                (EntryFilter::Hklm, "HKLM"),
                (EntryFilter::Issues, "Warnings"),
            ];
            for (f, label) in filters {
                let selected = self.filter == f;
                let btn = egui::Button::new(
                    RichText::new(label)
                        .size(12.0)
                        .color(if selected { p.text_on_accent() } else { p.text }),
                )
                .fill(if selected { p.accent } else { p.card })
                .stroke(Stroke::new(1.0, if selected { p.accent } else { p.stroke }))
                .corner_radius(CornerRadius::same(14));
                if ui.add(btn).clicked() {
                    self.filter = f;
                }
            }
        });

        ui.add_space(10.0);

        let entries = self.filtered_entries();
        if entries.is_empty() {
            Self::card_frame(p).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(28.0);
                    ui.label(RichText::new("No matching entries").size(15.0).strong());
                    ui.label(
                        RichText::new("Clear your filter or add new extensions from Add & Library.")
                            .color(p.text_muted),
                    );
                    ui.add_space(12.0);
                    if self.primary_button(ui, "Browse 53+ Extensions").clicked() {
                        self.page = Page::AddExtension;
                    }
                    ui.add_space(28.0);
                });
            });
            return;
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for entry in entries {
                    let row_id = entry.unique_id();
                    let is_selected = self.selected_entry_id.as_deref() == Some(&row_id);

                    let frame_fill = if is_selected {
                        p.accent_soft
                    } else {
                        p.card
                    };
                    let frame_stroke = if is_selected { p.accent } else { p.stroke };

                    egui::Frame::new()
                        .fill(frame_fill)
                        .stroke(Stroke::new(1.0, frame_stroke))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                // Smooth WinUI 3 ToggleSwitch
                                let sw = self.toggle_switch(
                                    ui,
                                    Id::unique(("entry_sw", &row_id)),
                                    entry.enabled,
                                );
                                if sw
                                    .on_hover_text(if entry.enabled {
                                        "Turn off (preserves registry values)"
                                    } else {
                                        "Turn on"
                                    })
                                    .clicked()
                                {
                                    match build_toggle_plan(&entry, !entry.enabled) {
                                        Ok(plan) => {
                                            if entry.scope == RegistryScope::Hklm && !self.is_elevated && !self.dry_run {
                                                self.notify(
                                                    InfoSeverity::Warning,
                                                    "HKLM entries require Administrator privileges. Click 'Elevate' in the sidebar.",
                                                    false,
                                                );
                                            } else if entry.scope == RegistryScope::Hkcu {
                                                // Effortless instant toggle for user-scope entries (auto-backed-up + Undo button!)
                                                self.execute_plan_now(plan);
                                            } else {
                                                self.confirm_modal = Some(ConfirmAction::ApplyPlan {
                                                    plan,
                                                    reason: "Modify this system-wide (HKLM) entry.".to_string(),
                                                });
                                            }
                                        }
                                        Err(e) => self.notify(InfoSeverity::Error, e.to_string(), false),
                                    }
                                }

                                ui.add_space(6.0);

                                // Extension pill
                                let ext_resp = ui.add(
                                    egui::Button::new(
                                        RichText::new(&entry.extension)
                                            .monospace()
                                            .size(13.0)
                                            .strong()
                                            .color(p.accent),
                                    )
                                    .fill(p.subtle)
                                    .stroke(Stroke::new(1.0, p.stroke))
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(Vec2::new(66.0, 26.0)),
                                );
                                if ext_resp.clicked() {
                                    self.selected_entry_id = Some(row_id.clone());
                                }

                                ui.add_space(4.0);

                                // Name + subtle subtitle
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.horizontal(|ui| {
                                        let name_resp = ui.add(
                                            egui::Label::new(
                                                RichText::new(&entry.display_name).size(13.5).strong(),
                                            )
                                            .sense(Sense::click()),
                                        );
                                        if name_resp.clicked() {
                                            self.selected_entry_id = Some(row_id.clone());
                                        }
                                        if entry.managed_by_app {
                                            self.badge(ui, "App", p.success_bg, p.success);
                                        }
                                    });
                                    let sub = format!(
                                        "{}  •  {}{}",
                                        entry.scope.short_label(),
                                        match entry.template_mode {
                                            TemplateMode::NullFile => "Empty file",
                                            TemplateMode::FileName => "Template file",
                                            TemplateMode::Data => "Binary data",
                                            TemplateMode::Command => "Command",
                                        },
                                        entry
                                            .prog_id
                                            .as_deref()
                                            .map(|pid| format!("  •  {pid}"))
                                            .unwrap_or_default()
                                    );
                                    ui.label(RichText::new(sub).size(11.0).color(p.text_muted));
                                });

                                // Right-aligned status & uniform-height actions
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if self.row_button(ui, "Remove", Some(p.danger)).clicked() {
                                        match build_remove_plan(&entry) {
                                            Ok(plan) => {
                                                self.confirm_modal = Some(ConfirmAction::ApplyPlan {
                                                    plan,
                                                    reason: "Remove this entry from Explorer's New menu (backed up automatically).".to_string(),
                                                });
                                            }
                                            Err(e) => self.notify(InfoSeverity::Error, e.to_string(), false),
                                        }
                                    }

                                    if self.row_button(ui, "Details", None).clicked() {
                                        self.selected_entry_id = Some(row_id.clone());
                                    }

                                    // One-click Win11 fix button when ProgId is missing
                                    if entry.health == RegistryHealth::MissingAssociation {
                                        if self
                                            .tinted_row_button(ui, "Fix Win11", p.warning_bg, p.warning)
                                            .on_hover_text("Create a clean ENMM ProgId so Windows 11 displays this item")
                                            .clicked()
                                        {
                                            match build_fix_association_plan(&entry) {
                                                Ok(plan) => self.execute_plan_now(plan),
                                                Err(e) => self.notify(InfoSeverity::Error, e.to_string(), false),
                                            }
                                        }
                                    }

                                    // Status pill
                                    let (bg, fg) = match entry.health {
                                        RegistryHealth::Healthy => (p.success_bg, p.success),
                                        RegistryHealth::Disabled => (p.subtle, p.text_muted),
                                        RegistryHealth::OverriddenByHkcu
                                        | RegistryHealth::MissingAssociation => (p.warning_bg, p.warning),
                                        _ => (p.danger_bg, p.danger),
                                    };
                                    self.badge(ui, entry.health.label(), bg, fg);
                                });
                            });
                        });
                    ui.add_space(5.0);
                }
            });
    }

    fn render_inspector(&mut self, ui: &mut egui::Ui, entry: &ExtensionEntry) {
        let p = self.palette();
        ui.horizontal(|ui| {
            ui.label(RichText::new(&entry.extension).size(20.0).monospace().strong().color(p.accent));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.row_button(ui, "Close", None).clicked() {
                    self.selected_entry_id = None;
                }
            });
        });
        ui.label(RichText::new(&entry.display_name).size(14.5).strong());
        ui.add_space(8.0);
        ui.separator();

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new("Registry Key").size(11.0).strong().color(p.text_muted));
            ui.label(RichText::new(entry.full_shell_new_path()).monospace().size(11.0));
            ui.add_space(8.0);

            ui.label(RichText::new("Association").size(11.0).strong().color(p.text_muted));
            match &entry.prog_id {
                Some(pid) => {
                    let src = entry.prog_id_source.map(|s| s.short_label()).unwrap_or("HKCR");
                    ui.label(RichText::new(format!("{pid} ({src})")).monospace().size(11.5));
                }
                None => {
                    ui.label(RichText::new("No ProgId — Windows 11 may omit it").color(p.warning));
                }
            }
            ui.add_space(8.0);

            ui.label(RichText::new("Template").size(11.0).strong().color(p.text_muted));
            ui.label(entry.template_mode.label());
            if !entry.template_value.is_empty() {
                ui.label(RichText::new(&entry.template_value).monospace().size(11.0));
            }
            ui.add_space(10.0);

            egui::CollapsingHeader::new("Raw Registry Values")
                .default_open(true)
                .show(ui, |ui| {
                    egui::Frame::new()
                        .fill(p.subtle)
                        .stroke(Stroke::new(1.0, p.stroke))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            if entry.values.is_empty() {
                                ui.label(RichText::new("(empty)").color(p.text_muted));
                            }
                            for (name, data) in &entry.values {
                                let label = if name.is_empty() { "(Default)" } else { name };
                                ui.label(
                                    RichText::new(format!("{label} ({})", data.type_name()))
                                        .monospace()
                                        .size(10.5)
                                        .strong(),
                                );
                                ui.label(
                                    RichText::new(data.display_preview())
                                        .monospace()
                                        .size(10.5)
                                        .color(p.text_muted),
                                );
                                ui.add_space(3.0);
                            }
                        });
                });

            if !entry.notes.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("Notes").size(11.0).strong().color(p.text_muted));
                for n in &entry.notes {
                    ui.label(RichText::new(format!("• {n}")).size(11.5).color(p.text_muted));
                }
            }

            if let Some((ref title, ref report)) = self.last_verification {
                ui.add_space(8.0);
                egui::CollapsingHeader::new(format!(
                    "Last Verification ({})",
                    if report.passed { "PASS" } else { "WARN" }
                ))
                .show(ui, |ui| {
                    ui.label(RichText::new(title).size(11.0).color(p.text_muted));
                    for (ok, msg) in &report.checks {
                        ui.label(
                            RichText::new(format!("{} {msg}", if *ok { "✓" } else { "✗" }))
                                .size(10.5)
                                .color(if *ok { p.success } else { p.danger }),
                        );
                    }
                });
            }

            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                if self.secondary_button(ui, "Edit").clicked() {
                    self.form_extension = entry.extension.clone();
                    self.form_display_name = entry.display_name.clone();
                    self.form_scope = entry.scope;
                    if matches!(entry.template_mode, TemplateMode::NullFile | TemplateMode::FileName) {
                        self.form_template_mode = entry.template_mode;
                    }
                    self.form_item_name = entry.item_name.clone().unwrap_or_default();
                    if entry.template_mode == TemplateMode::FileName {
                        self.form_use_inline_content = false;
                        self.form_custom_source_path = entry.template_value.clone();
                    }
                    self.page = Page::AddExtension;
                    self.refresh_preview_plan();
                }
                if self.secondary_button(ui, "Export .reg").clicked() {
                    self.export_entry_reg(entry);
                }
            });
        });
    }

    // -----------------------------------------------------------------------
    // Page 3: Add & Library (53 Presets + One-Click + Simple Custom Form)
    // -----------------------------------------------------------------------

    fn render_add_extension(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();

        ui.label(RichText::new("Add & Library").size(26.0).strong());
        ui.label(
            RichText::new("Click + Add on any preset, or create your own custom file type below.")
                .size(13.0)
                .color(p.text_muted),
        );
        ui.add_space(10.0);

        self.info_bar(ui);

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Scope + Search + Category Filter
                Self::card_frame(p).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.preset_search)
                                .hint_text("Search 53 presets (e.g. python, sql, yaml, react)...")
                                .desired_width(280.0)
                                .margin(Margin::symmetric(10, 6)),
                        );
                        ui.separator();
                        ui.label(RichText::new("Target:").size(12.0).color(p.text_muted));
                        if ui
                            .selectable_label(self.form_scope == RegistryScope::Hkcu, "Current User (HKCU)")
                            .clicked()
                        {
                            self.form_scope = RegistryScope::Hkcu;
                            self.refresh_preview_plan();
                        }
                        if ui
                            .selectable_label(self.form_scope == RegistryScope::Hklm, "All Users (HKLM)")
                            .clicked()
                        {
                            self.form_scope = RegistryScope::Hklm;
                            self.refresh_preview_plan();
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        for cat in ["All", "Languages", "Web", "Data & Config", "Scripts & DevOps", "Docs & Notes"] {
                            let sel = self.preset_category == cat;
                            let btn = egui::Button::new(
                                RichText::new(cat)
                                    .size(11.5)
                                    .color(if sel { p.text_on_accent() } else { p.text }),
                            )
                            .fill(if sel { p.accent } else { p.subtle })
                            .stroke(Stroke::new(1.0, if sel { p.accent } else { p.stroke }))
                            .corner_radius(CornerRadius::same(14));
                            if ui.add(btn).clicked() {
                                self.preset_category = cat.to_string();
                            }
                        }
                    });

                    ui.add_space(10.0);

                    let q = self.preset_search.trim().to_lowercase();
                    let matching: Vec<_> = builtin_presets()
                        .iter()
                        .filter(|pr| self.preset_category == "All" || pr.category == self.preset_category)
                        .filter(|pr| {
                            q.is_empty()
                                || pr.extension.to_lowercase().contains(&q)
                                || pr.display_name.to_lowercase().contains(&q)
                                || pr.category.to_lowercase().contains(&q)
                        })
                        .collect();

                    let cols_count = ((ui.available_width() / 220.0).floor() as usize).clamp(2, 4);
                    for row in matching.chunks(cols_count) {
                        ui.columns(cols_count, |cols| {
                            for (idx, preset) in row.iter().enumerate() {
                                let (same, _) =
                                    find_duplicates(&self.entries, preset.extension, self.form_scope);
                                let already_added = !same.is_empty();

                                egui::Frame::new()
                                    .fill(p.subtle)
                                    .stroke(Stroke::new(1.0, p.stroke))
                                    .corner_radius(CornerRadius::same(7))
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .show(&mut cols[idx], |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing.y = 1.0;
                                                ui.label(
                                                    RichText::new(preset.extension)
                                                        .monospace()
                                                        .size(13.0)
                                                        .strong()
                                                        .color(p.accent),
                                                );
                                                ui.label(
                                                    RichText::new(preset.display_name)
                                                        .size(11.0)
                                                        .color(p.text_muted),
                                                );
                                            });
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if already_added {
                                                    self.badge(ui, "Added", p.success_bg, p.success);
                                                } else if self
                                                    .tinted_row_button(ui, "+ Add", p.accent_soft, p.accent)
                                                    .clicked()
                                                {
                                                    self.quick_add_extension(
                                                        preset.extension,
                                                        self.form_scope,
                                                    );
                                                }
                                                if self
                                                    .row_button(ui, "Edit", None)
                                                    .on_hover_text("Load into custom form below")
                                                    .clicked()
                                                {
                                                    self.load_preset_into_form(preset.extension);
                                                }
                                            });
                                        });
                                    });
                            }
                        });
                        ui.add_space(5.0);
                    }
                });

                ui.add_space(14.0);

                // Custom Extension Card (clean & progressive disclosure!)
                Self::card_frame(p).show(ui, |ui| {
                    ui.label(RichText::new("Custom Extension").size(15.5).strong());
                    ui.label(
                        RichText::new("Create any extension with a blank file or your own starter template.")
                            .size(12.0)
                            .color(p.text_muted),
                    );
                    ui.add_space(10.0);

                    let mut changed = false;
                    egui::Grid::new("custom_ext_grid")
                        .num_columns(2)
                        .spacing([14.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("Extension");
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.form_extension)
                                        .hint_text("e.g. .py or .custom")
                                        .desired_width(240.0),
                                )
                                .changed()
                            {
                                // Auto-fill friendly name when typing an extension!
                                if self.form_display_name.trim().is_empty() {
                                    if let Ok(norm) = normalize_and_validate_extension(&self.form_extension) {
                                        if let Some(pr) = find_preset(&norm) {
                                            self.form_display_name = pr.display_name.to_string();
                                        }
                                    }
                                }
                                changed = true;
                            }
                            ui.end_row();

                            ui.label("Menu Label");
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.form_display_name)
                                        .hint_text("e.g. Python File")
                                        .desired_width(240.0),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                            ui.end_row();

                            ui.label("New File Type");
                            ui.horizontal(|ui| {
                                if ui
                                    .radio_value(
                                        &mut self.form_template_mode,
                                        TemplateMode::NullFile,
                                        "Empty file (NullFile)",
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }
                                if ui
                                    .radio_value(
                                        &mut self.form_template_mode,
                                        TemplateMode::FileName,
                                        "Starter template (FileName)",
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }
                            });
                            ui.end_row();
                        });

                    if self.form_template_mode == TemplateMode::FileName {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .radio_value(&mut self.form_use_inline_content, true, "Write starter text")
                                .changed()
                            {
                                changed = true;
                            }
                            if ui
                                .radio_value(&mut self.form_use_inline_content, false, "Pick file from disk")
                                .changed()
                            {
                                changed = true;
                            }
                            ui.add_space(10.0);
                            ui.label(RichText::new("Filename:").color(p.text_muted));
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.form_template_filename)
                                        .hint_text("template.py")
                                        .desired_width(160.0),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        });
                        if self.form_use_inline_content {
                            if ui
                                .add(
                                    egui::TextEdit::multiline(&mut self.form_template_content)
                                        .font(egui::TextStyle::Monospace)
                                        .desired_rows(5)
                                        .desired_width(f32::INFINITY),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        } else {
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut self.form_custom_source_path)
                                            .hint_text("Choose a template file...")
                                            .desired_width(340.0),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }
                                if self.secondary_button(ui, "Browse...").clicked() {
                                    if let Some(path) = rfd::FileDialog::new()
                                        .set_title("Choose Template File")
                                        .pick_file()
                                    {
                                        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                                            self.form_template_filename = name.to_string();
                                        }
                                        self.form_custom_source_path = path.to_string_lossy().to_string();
                                        changed = true;
                                    }
                                }
                            });
                        }
                    }

                    ui.add_space(8.0);
                    egui::CollapsingHeader::new("Advanced options (ProgId & ItemName)")
                        .default_open(self.show_advanced_form)
                        .show(ui, |ui| {
                            if ui
                                .checkbox(
                                    &mut self.form_create_prog_id,
                                    "Auto-create Windows 11 ProgId if missing (recommended)",
                                )
                                .changed()
                            {
                                changed = true;
                            }
                            ui.horizontal(|ui| {
                                ui.label("Custom ProgId:");
                                if ui.text_edit_singleline(&mut self.form_custom_prog_id).changed() {
                                    changed = true;
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Custom ItemName:");
                                if ui.text_edit_singleline(&mut self.form_item_name).changed() {
                                    changed = true;
                                }
                            });
                        });

                    if changed {
                        self.refresh_preview_plan();
                    }

                    ui.add_space(10.0);

                    // Primary action row
                    ui.horizontal(|ui| {
                        let lbl = if self.dry_run {
                            "Simulate Add (Dry-Run)"
                        } else {
                            "Apply Changes"
                        };
                        if self.primary_button(ui, lbl).clicked() {
                            match (
                                normalize_and_validate_extension(&self.form_extension),
                                validate_display_name(&self.form_display_name),
                            ) {
                                (Ok(_), Ok(_)) => {
                                    self.refresh_preview_plan();
                                    if let Some(plan) = self.preview_plan.clone() {
                                        if plan.has_overwrites || (plan.requires_admin && !self.is_elevated) {
                                            self.confirm_modal = Some(ConfirmAction::ApplyPlan {
                                                plan,
                                                reason: "Review the exact registry changes below before confirming.".to_string(),
                                            });
                                        } else {
                                            self.execute_plan_now(plan);
                                        }
                                    } else if let Some(err) = self.preview_error.clone() {
                                        self.notify(InfoSeverity::Error, err, false);
                                    }
                                }
                                (Err(e), _) | (_, Err(e)) => {
                                    self.notify(InfoSeverity::Error, e.to_string(), false);
                                }
                            }
                        }

                        if self.secondary_button(ui, "Open Templates Folder").clicked() {
                            let _ = open_folder_in_explorer(&user_templates_dir());
                        }
                    });

                    // Collapsible exact registry preview (clean for beginners, transparent for power users)
                    ui.add_space(10.0);
                    egui::CollapsingHeader::new("Preview exact registry changes")
                        .default_open(false)
                        .show(ui, |ui| {
                            if let Some(ref err) = self.preview_error {
                                ui.label(RichText::new(err).color(p.danger));
                            } else if let Some(ref plan) = self.preview_plan {
                                for w in &plan.warnings {
                                    ui.label(RichText::new(format!("⚠ {w}")).size(11.5).color(p.warning));
                                }
                                egui::Frame::new()
                                    .fill(p.subtle)
                                    .stroke(Stroke::new(1.0, p.stroke))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        for op in &plan.operations {
                                            ui.label(
                                                RichText::new(op.summary())
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(if op.is_overwrite() { p.warning } else { p.text }),
                                            );
                                        }
                                    });
                            } else {
                                ui.label(
                                    RichText::new("Fill out Extension and Menu Label above to preview exact registry operations.")
                                        .color(p.text_muted),
                                );
                            }
                        });
                });
            });
    }

    // -----------------------------------------------------------------------
    // Page 4: Backups & Undo
    // -----------------------------------------------------------------------

    fn render_backups(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Backups & Undo").size(26.0).strong());
                ui.label(
                    RichText::new("Every change is backed up automatically so you can always revert safely.")
                        .size(13.0)
                        .color(p.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.secondary_button(ui, "Open Folder").clicked() {
                    let _ = open_folder_in_explorer(&backups_dir());
                }
                let has_undo = self.backups.iter().any(|b| !b.undone);
                ui.add_enabled_ui(has_undo, |ui| {
                    if self.secondary_button(ui, "Undo Last Change").clicked() {
                        self.undo_last_change();
                    }
                });
            });
        });
        ui.add_space(10.0);
        self.info_bar(ui);

        if self.backups.is_empty() {
            self.card(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(28.0);
                    ui.label(RichText::new("No backups yet").size(15.0).strong());
                    ui.label(
                        RichText::new("Backups appear here automatically whenever you change an entry.")
                            .color(p.text_muted),
                    );
                    ui.add_space(28.0);
                });
            });
            return;
        }

        let list = self.backups.clone();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for b in list {
                    Self::card_frame(p).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&b.description).size(13.5).strong());
                                    if b.undone {
                                        self.badge(ui, "Undone", p.subtle, p.text_muted);
                                    }
                                    if let Some(scope) = b.scope {
                                        self.badge(ui, scope.short_label(), p.info_bg, p.accent);
                                    }
                                });
                                ui.label(
                                    RichText::new(format!(
                                        "{}  •  {} snapshot(s)",
                                        b.timestamp.format("%Y-%m-%d %H:%M:%S UTC"),
                                        b.snapshots.len()
                                    ))
                                    .size(11.5)
                                    .color(p.text_muted),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if self.row_button(ui, "Delete", Some(p.danger)).clicked() {
                                    self.confirm_modal = Some(ConfirmAction::DeleteBackup(b.id.clone()));
                                }
                                if self.row_button(ui, "Export .reg", None).clicked() {
                                    self.export_backup_reg(&b);
                                }
                                if self.row_button(ui, "Restore", Some(p.accent)).clicked() {
                                    self.confirm_modal = Some(ConfirmAction::RestoreBackup(b.clone()));
                                }
                            });
                        });
                    });
                    ui.add_space(6.0);
                }
            });
    }

    // -----------------------------------------------------------------------
    // Page 5: Profiles & Export
    // -----------------------------------------------------------------------

    fn render_profiles(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        ui.label(RichText::new("Profiles & Export").size(26.0).strong());
        ui.label(
            RichText::new("Save your setup as a shareable JSON profile or standard Windows .reg file.")
                .size(13.0)
                .color(p.text_muted),
        );
        ui.add_space(10.0);
        self.info_bar(ui);

        ui.columns(2, |cols| {
            egui::Frame::new()
                .fill(p.card)
                .stroke(Stroke::new(1.0, p.stroke))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(16))
                .show(&mut cols[0], |ui| {
                    ui.label(RichText::new("Export").size(16.0).strong());
                    ui.add_space(8.0);
                    ui.label(RichText::new("Profile name").size(11.5).color(p.text_muted));
                    ui.add(egui::TextEdit::singleline(&mut self.profile_name).desired_width(f32::INFINITY));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Description").size(11.5).color(p.text_muted));
                    ui.add(egui::TextEdit::singleline(&mut self.profile_description).desired_width(f32::INFINITY));
                    ui.add_space(6.0);
                    ui.checkbox(&mut self.profile_only_managed, "Only entries added by this app");
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if self.primary_button(ui, "Export JSON...").clicked() {
                            let subset: Vec<&ExtensionEntry> = self
                                .entries
                                .iter()
                                .filter(|e| !self.profile_only_managed || e.managed_by_app)
                                .collect();
                            if subset.is_empty() {
                                self.notify(InfoSeverity::Warning, "No matching entries to export.", false);
                            } else if let Some(path) = rfd::FileDialog::new()
                                .set_title("Save Profile")
                                .set_file_name("new_menu_profile.json")
                                .add_filter("JSON Profile", &["json"])
                                .save_file()
                            {
                                let prof = entries_to_profile(
                                    self.profile_name.clone(),
                                    self.profile_description.clone(),
                                    RegistryScope::Hkcu,
                                    &subset,
                                );
                                match save_profile(&path, &prof) {
                                    Ok(()) => self.notify(
                                        InfoSeverity::Success,
                                        format!("Saved profile to {}", path.display()),
                                        false,
                                    ),
                                    Err(e) => self.notify(InfoSeverity::Error, format!("Save failed: {e}"), false),
                                }
                            }
                        }
                        if self.secondary_button(ui, "Export .reg...").clicked() {
                            self.export_all_entries_reg(self.profile_only_managed);
                        }
                    });
                });

            egui::Frame::new()
                .fill(p.card)
                .stroke(Stroke::new(1.0, p.stroke))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(16))
                .show(&mut cols[1], |ui| {
                    ui.label(RichText::new("Import Profile").size(16.0).strong());
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("All entries are strictly validated before applying.")
                            .size(12.0)
                            .color(p.text_muted),
                    );
                    ui.add_space(10.0);
                    if self.secondary_button(ui, "Choose JSON Profile...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_title("Open Extension Profile")
                            .add_filter("JSON Profile", &["json"])
                            .pick_file()
                        {
                            match load_profile(&path) {
                                Ok(profile) => {
                                    self.loaded_profile_path = Some(path.to_string_lossy().to_string());
                                    self.loaded_profile = Some(profile);
                                    self.notify(InfoSeverity::Success, "Profile loaded and validated.", false);
                                }
                                Err(e) => {
                                    self.loaded_profile = None;
                                    self.notify(InfoSeverity::Error, format!("Import failed: {e}"), false);
                                }
                            }
                        }
                    }

                    if let Some(profile) = self.loaded_profile.clone() {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(format!("{} ({} items)", profile.name, profile.entries.len()))
                                .strong(),
                        );
                        if let Some(ref pth) = self.loaded_profile_path {
                            ui.label(RichText::new(pth).size(10.5).color(p.text_muted));
                        }
                        ui.add_space(6.0);
                        for cfg in &profile.entries {
                            ui.label(
                                RichText::new(format!("• {} — {}", cfg.extension, cfg.display_name))
                                    .monospace()
                                    .size(11.5),
                            );
                        }
                        ui.add_space(10.0);
                        if self.primary_button(ui, "Apply Profile").clicked() {
                            self.confirm_modal = Some(ConfirmAction::ImportProfile(profile));
                        }
                    }
                });
        });
    }

    // -----------------------------------------------------------------------
    // Page 6: Activity Log
    // -----------------------------------------------------------------------

    fn render_activity(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Activity Log").size(26.0).strong());
                ui.label(
                    RichText::new("History of scans, dry runs, registry changes, and verifications.")
                        .size(13.0)
                        .color(p.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.secondary_button(ui, "Clear").clicked() {
                    self.audit_log.clear();
                }
            });
        });
        ui.add_space(10.0);

        self.card(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.audit_log.is_empty() {
                        ui.label(RichText::new("No activity yet.").color(p.text_muted));
                    }
                    for entry in &self.audit_log {
                        let (tag, col) = match entry.level {
                            AuditLevel::Info => ("INFO", p.text_muted),
                            AuditLevel::Success => ("OK", p.success),
                            AuditLevel::Warning => ("WARN", p.warning),
                            AuditLevel::Error => ("ERR", p.danger),
                            AuditLevel::DryRun => ("DRY", p.accent),
                        };
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(entry.timestamp.format("%H:%M:%S").to_string())
                                    .monospace()
                                    .size(11.0)
                                    .color(p.text_muted),
                            );
                            ui.label(
                                RichText::new(format!("{tag:4}"))
                                    .monospace()
                                    .size(11.0)
                                    .strong()
                                    .color(col),
                            );
                            ui.label(RichText::new(&entry.message).size(12.0));
                        });
                    }
                });
        });
    }

    // -----------------------------------------------------------------------
    // Fluent ContentDialog-style confirmation modal
    // -----------------------------------------------------------------------

    fn render_confirm_modal(&mut self, ctx: &egui::Context) {
        let Some(action) = self.confirm_modal.clone() else {
            return;
        };
        let p = self.palette();
        let mut close = false;
        let mut confirm = false;

        let title = match &action {
            ConfirmAction::ApplyPlan { plan, .. } => plan.title.clone(),
            ConfirmAction::RestartExplorer => "Restart Windows Explorer".to_string(),
            ConfirmAction::RestoreBackup(_) => "Restore backup".to_string(),
            ConfirmAction::DeleteBackup(_) => "Delete backup".to_string(),
            ConfirmAction::ImportProfile(pr) => format!("Import '{}'", pr.name),
            ConfirmAction::InstallPack { name, .. } => format!("Add {name} pack"),
        };

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(500.0)
            .show(ctx, |ui| {
                match &action {
                    ConfirmAction::ApplyPlan { plan, reason } => {
                        ui.label(reason);
                        for w in &plan.warnings {
                            ui.label(RichText::new(format!("⚠ {w}")).size(12.0).color(p.warning));
                        }
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical().max_height(210.0).show(ui, |ui| {
                            egui::Frame::new()
                                .fill(p.subtle)
                                .stroke(Stroke::new(1.0, p.stroke))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    for op in &plan.operations {
                                        ui.label(RichText::new(op.summary()).monospace().size(11.0));
                                    }
                                });
                        });
                    }
                    ConfirmAction::RestartExplorer => {
                        ui.label("File Explorer will briefly close and reopen to refresh the right-click → New menu.");
                    }
                    ConfirmAction::RestoreBackup(b) => {
                        ui.label(format!("Restore '{}' ({} snapshot(s))?", b.description, b.snapshots.len()));
                    }
                    ConfirmAction::DeleteBackup(id) => {
                        ui.label(format!("Delete backup file '{id}.json'? Your registry will not be changed."));
                    }
                    ConfirmAction::ImportProfile(pr) => {
                        ui.label(format!("Apply {} extension(s) from '{}'?", pr.entries.len(), pr.name));
                    }
                    ConfirmAction::InstallPack { name, configs } => {
                        ui.label(format!("Add {} new extension(s) from the {name} starter pack?", configs.len()));
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for cfg in configs {
                                self.badge(ui, &cfg.extension, p.info_bg, p.accent);
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Each extension is backed up automatically and can be undone anytime.")
                                .size(11.5)
                                .color(p.text_muted),
                        );
                    }
                }

                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.primary_button(ui, "Confirm").clicked() {
                            confirm = true;
                            close = true;
                        }
                        if self.secondary_button(ui, "Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            });

        if close {
            self.confirm_modal = None;
        }
        if confirm {
            match action {
                ConfirmAction::ApplyPlan { plan, .. } => self.execute_plan_now(plan),
                ConfirmAction::RestartExplorer => self.start_restart_explorer(ctx.clone()),
                ConfirmAction::RestoreBackup(b) => self.restore_backup_now(&b, false),
                ConfirmAction::DeleteBackup(id) => match delete_backup(&id) {
                    Ok(()) => {
                        self.reload_backups();
                        self.notify(InfoSeverity::Info, "Backup deleted.", false);
                    }
                    Err(e) => self.notify(InfoSeverity::Error, e.to_string(), false),
                },
                ConfirmAction::ImportProfile(profile) => {
                    let mut plans = Vec::new();
                    for cfg in &profile.entries {
                        match build_add_plan(cfg) {
                            Ok(plan) => plans.push(plan),
                            Err(e) => self.log(
                                AuditLevel::Error,
                                format!("Skipped {}: {e}", cfg.extension),
                            ),
                        }
                    }
                    self.execute_plans_batch(plans, &format!("profile '{}'", profile.name));
                }
                ConfirmAction::InstallPack { name, configs } => {
                    let mut plans = Vec::new();
                    for cfg in &configs {
                        match build_add_plan(cfg) {
                            Ok(plan) => plans.push(plan),
                            Err(e) => self.log(
                                AuditLevel::Error,
                                format!("Skipped {}: {e}", cfg.extension),
                            ),
                        }
                    }
                    self.execute_plans_batch(plans, &format!("{name} pack"));
                }
            }
        }
    }
}

impl eframe::App for ExplorerMenuApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.theme_applied {
            self.apply_theme(&ctx);
        }
        self.poll_bg_events(&ctx);

        self.render_sidebar(ui);

        let p = self.palette();
        egui::CentralPanel::default_margins()
            .frame(
                egui::Frame::new()
                    .fill(p.canvas)
                    .inner_margin(Margin::symmetric(24, 18)),
            )
            .show(ui, |ui| match self.page {
                Page::Home => self.render_home(ui),
                Page::Installed => self.render_installed(ui),
                Page::AddExtension => self.render_add_extension(ui),
                Page::Backups => self.render_backups(ui),
                Page::Profiles => self.render_profiles(ui),
                Page::Activity => self.render_activity(ui),
            });

        self.render_confirm_modal(&ctx);
    }
}
