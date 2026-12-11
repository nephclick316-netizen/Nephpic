//! The Home screen: Nephclick design language (Light & Dark), Recent Projects & Files in cards,
//! and auto-scanned recent computer folders (Desktop, Downloads, Pictures) in cards.
//! No external Website, Discord, or GitHub links.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use craft::ui::primitives::{Priority, TextureState, ThumbRequest};
use craft::ui::runtime::overlay::{self, OpenFilter};
use craft::ui::shell::{StartAction, ThumbKey};
use egui::{Align, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

use super::NephpicApp;

/// Recent projects listed on the Home screen.
const HOME_RECENT: usize = 16;

/// Max images shown from auto-scanned computer folders.
const HOME_FOLDER_LIMIT: usize = 24;

/// How long a scanned folder list stays cached before re-reading the filesystem.
const FOLDER_RESCAN_INTERVAL: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HomeTab {
    All,
    RecentProjects,
    Desktop,
    Downloads,
    Pictures,
}

impl HomeTab {
    const ALL: [Self; 5] = [Self::All, Self::RecentProjects, Self::Desktop, Self::Downloads, Self::Pictures];

    fn label(self) -> &'static str {
        match self {
            Self::All => "Overview",
            Self::RecentProjects => "Recent Projects",
            Self::Desktop => "Desktop",
            Self::Downloads => "Downloads",
            Self::Pictures => "Pictures",
        }
    }
}

#[derive(Clone, Debug)]
struct FolderImageEntry {
    path: PathBuf,
    name: String,
    folder_label: &'static str,
    ext: String,
    modified: SystemTime,
}

#[derive(Clone)]
struct HomeUiState {
    active_tab: HomeTab,
    search: String,
    cached_folders: Vec<FolderImageEntry>,
    last_scan: Option<Instant>,
}

impl Default for HomeUiState {
    fn default() -> Self {
        Self { active_tab: HomeTab::All, search: String::new(), cached_folders: Vec::new(), last_scan: None }
    }
}

fn home_state_id() -> egui::Id {
    egui::Id::unique("nephclick_home_ui_state")
}

fn is_supported_image_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "psd" | "psb" | "pcraft" | "heic" | "heif" | "tif" | "tiff" | "bmp" | "gif" | "svg" | "avif" | "tga" | "qoi"
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn scan_recent_computer_folders() -> Vec<FolderImageEntry> {
    let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from) else {
        return Vec::new();
    };
    let targets: [(&'static str, PathBuf); 3] = [("Desktop", home.join("Desktop")), ("Downloads", home.join("Downloads")), ("Pictures", home.join("Pictures"))];
    let mut entries = Vec::new();
    for (label, dir) in targets {
        let Ok(read_dir) = std::fs::read_dir(&dir) else { continue };
        for entry in read_dir.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(ext_os) = path.extension().and_then(|e| e.to_str()) else { continue };
            if !is_supported_image_ext(ext_os) {
                continue;
            }
            let ext = ext_os.to_ascii_uppercase();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("Untitled").to_string();
            if name.starts_with('.') {
                continue;
            }
            let modified = entry.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            entries.push(FolderImageEntry { path, name, folder_label: label, ext, modified });
        }
    }
    entries.sort_by(|a, b| b.modified.cmp(&a.modified));
    entries.truncate(HOME_FOLDER_LIMIT);
    entries
}

#[cfg(target_arch = "wasm32")]
fn scan_recent_computer_folders() -> Vec<FolderImageEntry> {
    Vec::new()
}

/// The Home screen in the document area.
pub(super) fn start_screen(app: &mut NephpicApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let t = crate::theme::Tokens::get(&ctx);
    let mut state = ctx.data_mut(|d| d.get_temp::<HomeUiState>(home_state_id()).unwrap_or_default());

    // Refresh computer folder scan periodically.
    let needs_scan = state.last_scan.is_none_or(|ts| ts.elapsed() >= FOLDER_RESCAN_INTERVAL);
    if needs_scan {
        state.cached_folders = scan_recent_computer_folders();
        state.last_scan = Some(Instant::now());
    }

    let show_recent = !cfg!(target_arch = "wasm32") && app.session.prefs().interface.show_home_recent_files;
    let recent = if show_recent { crate::home_recent_ui::recent_files(app, HOME_RECENT) } else { Vec::new() };
    let thumbs = crate::home_recent_ui::thumbnails(&ctx);

    let mut pending_actions: Vec<StartAction> = Vec::new();
    let mut open_ai = false;
    let mut open_prefs = false;
    let mut switch_theme: Option<crate::theme::AppTheme> = None;

    // Outer alabaster / obsidian canvas fill
    let full_rect = ui.available_rect_before_wrap();
    let compact = full_rect.width() < 1360.0;
    let very_narrow = full_rect.width() < 1020.0;
    ui.painter().rect_filled(full_rect, CornerRadius::ZERO, t.chrome);

    let outer_pad_x = if very_narrow { 10 } else if compact { 14 } else { 20 };
    let outer_pad_y = if compact { 12 } else { 16 };

    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(outer_pad_x, outer_pad_y)).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            // ---- Left floating pill rail (responsive for 13"/14"+ screens; no Color Palette here) ----
            let rail_w = if compact { 48.0 } else { 56.0 };
            let badge_sz = if compact { 34.0 } else { 40.0 };
            ui.allocate_ui_with_layout(Vec2::new(rail_w, ui.available_height()), Layout::top_down(Align::Center), |ui| {
                // Brand badge circle in signature vermilion-orange
                let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(badge_sz), Sense::hover());
                ui.painter().circle_filled(badge_rect.center(), badge_sz * 0.5, t.accent);
                ui.painter().text(
                    badge_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "N",
                    FontId::proportional(if compact { 15.0 } else { 18.0 }),
                    Color32::WHITE,
                );

                ui.add_space(if compact { 10.0 } else { 14.0 });

                // Light / Dark floating pill switcher
                egui::Frame::NONE
                    .fill(t.card)
                    .stroke(Stroke::new(1.0, t.card_border))
                    .corner_radius(CornerRadius::same(22))
                    .inner_margin(egui::Margin::symmetric(5, 5))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            let sun_bg = if !t.dark { t.primary_bg } else { Color32::TRANSPARENT };
                            let sun_fg = if !t.dark { t.primary_text } else { t.icon };
                            if rail_circle_btn(ui, "☀", "Nephclick Light Mode", sun_bg, sun_fg, compact) {
                                switch_theme = Some(crate::theme::AppTheme::nephclick_light());
                            }
                            ui.add_space(4.0);
                            let moon_bg = if t.dark { t.primary_bg } else { Color32::TRANSPARENT };
                            let moon_fg = if t.dark { t.primary_text } else { t.icon };
                            if rail_circle_btn(ui, "☾", "Nephclick Dark Mode", moon_bg, moon_fg, compact) {
                                switch_theme = Some(crate::theme::AppTheme::nephclick_dark());
                            }
                        });
                    });

                ui.add_space(if compact { 10.0 } else { 14.0 });

                // Main vertical navigation pill (Color Palette lives under Window > Color Palette)
                egui::Frame::NONE
                    .fill(t.card)
                    .stroke(Stroke::new(1.0, t.card_border))
                    .corner_radius(CornerRadius::same(22))
                    .inner_margin(egui::Margin::symmetric(5, 6))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            let _ = rail_circle_btn(ui, "⌂", "Home", t.primary_bg, t.primary_text, compact);
                            ui.add_space(5.0);
                            if rail_circle_btn(ui, "+", "New Document", Color32::TRANSPARENT, t.icon, compact) {
                                pending_actions.push(StartAction::New);
                            }
                            ui.add_space(5.0);
                            if rail_circle_btn(ui, "📂", "Open File", Color32::TRANSPARENT, t.icon, compact) {
                                pending_actions.push(StartAction::Open);
                            }
                            ui.add_space(5.0);
                            {
                                let sz = if compact { 32.0 } else { 36.0 };
                                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(sz), Sense::click());
                                let mark = if resp.hovered() { sz * 0.78 } else { sz * 0.72 };
                                crate::nephclick_ai::paint_agent_icon(ui.painter(), rect.center(), mark, t.accent, false, 0.0);
                                if resp.on_hover_text("Nephclick Agent").clicked() {
                                    open_ai = true;
                                }
                            }
                            ui.add_space(5.0);
                            if rail_circle_btn(ui, "⚙", "Preferences & OpenRouter AI Key", Color32::TRANSPARENT, t.icon, compact) {
                                open_prefs = true;
                            }
                        });
                    });
            });

            ui.add_space(if compact { 12.0 } else { 20.0 });

            // ---- Main content column ----
            ui.vertical(|ui| {
                // Top floating pill navigation bar + search box (wraps cleanly on 13"/14" screens)
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    egui::Frame::NONE
                        .fill(t.card)
                        .stroke(Stroke::new(1.0, t.card_border))
                        .corner_radius(CornerRadius::same(22))
                        .inner_margin(egui::Margin::symmetric(5, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                for tab in HomeTab::ALL {
                                    let active = state.active_tab == tab;
                                    let bg = if active { t.primary_bg } else { Color32::TRANSPARENT };
                                    let fg = if active { t.primary_text } else { t.text_dim };
                                    let btn = egui::Button::new(RichText::new(tab.label()).size(if compact { 12.0 } else { 13.0 }).color(fg))
                                        .fill(bg)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(16))
                                        .min_size(Vec2::new(0.0, if compact { 28.0 } else { 32.0 }));
                                    if ui.add(btn).clicked() {
                                        state.active_tab = tab;
                                    }
                                }
                            });
                        });

                    egui::Frame::NONE
                        .fill(t.card)
                        .stroke(Stroke::new(1.0, t.card_border))
                        .corner_radius(CornerRadius::same(18))
                        .inner_margin(egui::Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut state.search)
                                    .hint_text("Search files & folders…")
                                    .frame(egui::Frame::NONE)
                                    .desired_width(if compact { 150.0 } else { 200.0 }),
                            );
                        });
                });

                ui.add_space(if compact { 14.0 } else { 20.0 });

                // Hero greeting + quick actions (responsive wrap so buttons never overlap title on 13"/14")
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(12.0, 10.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Welcome to Nephpic").size(if compact { 22.0 } else { 28.0 }).strong().color(t.text));
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("Open a recent project, browse local folders, or prompt Nephclick AI.")
                                .size(if compact { 12.5 } else { 13.5 })
                                .color(t.text_dim),
                        );
                    });

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                        let btn_h = if compact { 32.0 } else { 36.0 };
                        let new_btn = egui::Button::new(RichText::new("+ New Document").size(if compact { 12.5 } else { 13.5 }).strong().color(t.primary_text))
                            .fill(t.primary_bg)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(18))
                            .min_size(Vec2::new(if compact { 118.0 } else { 138.0 }, btn_h));
                        if ui.add(new_btn).clicked() {
                            pending_actions.push(StartAction::New);
                        }

                        let open_btn = egui::Button::new(RichText::new("Open File…").size(if compact { 12.5 } else { 13.5 }).color(t.text))
                            .fill(t.card)
                            .stroke(Stroke::new(1.0, t.card_border))
                            .corner_radius(CornerRadius::same(18))
                            .min_size(Vec2::new(if compact { 96.0 } else { 108.0 }, btn_h));
                        if ui.add(open_btn).clicked() {
                            pending_actions.push(StartAction::Open);
                        }

                        let ai_btn = egui::Button::new(RichText::new("Nephclick Agent").size(if compact { 12.5 } else { 13.5 }).strong().color(Color32::WHITE))
                            .fill(t.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(18))
                            .min_size(Vec2::new(if compact { 114.0 } else { 128.0 }, btn_h));
                        if ui.add(ai_btn).clicked() {
                            open_ai = true;
                        }
                    });
                });

                ui.add_space(18.0);

                // Scrollable cards area
                let query = state.search.trim().to_ascii_lowercase();
                let source = crate::home_recent_ui::source(app, &ctx);

                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    // 1. Recent Projects & Files section
                    let show_recent_section = matches!(state.active_tab, HomeTab::All | HomeTab::RecentProjects);
                    if show_recent_section {
                        let filtered_recent: Vec<_> = recent
                            .iter()
                            .filter(|r| query.is_empty() || r.name.to_ascii_lowercase().contains(&query))
                            .collect();

                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Recent Projects & Files").size(16.0).strong().color(t.text));
                            ui.add_space(6.0);
                            pill_badge(ui, &format!("{}", filtered_recent.len()), t.accent_soft, t.accent_text);
                            if !recent.is_empty() {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(egui::Button::new(RichText::new("Clear Recent").size(12.0).color(t.text_dim)).frame(false))
                                        .clicked()
                                    {
                                        pending_actions.push(StartAction::ClearRecent);
                                    }
                                });
                            }
                        });
                        ui.add_space(10.0);

                        if filtered_recent.is_empty() {
                            empty_card(ui, &t, "No recent projects yet. Create a new document or drop an image anywhere to begin.");
                        } else {
                            render_card_grid(ui, &ctx, &t, &thumbs, &source, filtered_recent.len(), |i| {
                                let item = filtered_recent[i];
                                let ext = item
                                    .path
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .unwrap_or("FILE")
                                    .to_ascii_uppercase();
                                CardMeta {
                                    path: item.path.clone(),
                                    title: item.name.clone(),
                                    subtitle: item
                                        .path
                                        .parent()
                                        .and_then(|p| p.file_name())
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("Project")
                                        .to_string(),
                                    badge: ext,
                                    removable: true,
                                }
                            }, &mut pending_actions);
                        }
                        ui.add_space(24.0);
                    }

                    // 2. Auto-scanned Recent Computer Folders section
                    let show_folders_section = !matches!(state.active_tab, HomeTab::RecentProjects);
                    if show_folders_section {
                        let filtered_folders: Vec<&FolderImageEntry> = state
                            .cached_folders
                            .iter()
                            .filter(|entry| match state.active_tab {
                                HomeTab::Desktop => entry.folder_label == "Desktop",
                                HomeTab::Downloads => entry.folder_label == "Downloads",
                                HomeTab::Pictures => entry.folder_label == "Pictures",
                                _ => true,
                            })
                            .filter(|entry| query.is_empty() || entry.name.to_ascii_lowercase().contains(&query))
                            .collect();

                        let heading = match state.active_tab {
                            HomeTab::Desktop => "Desktop Images",
                            HomeTab::Downloads => "Downloads Images",
                            HomeTab::Pictures => "Pictures Folder",
                            _ => "Recent Computer Folders (Desktop · Downloads · Pictures)",
                        };

                        ui.horizontal(|ui| {
                            ui.label(RichText::new(heading).size(16.0).strong().color(t.text));
                            ui.add_space(6.0);
                            pill_badge(ui, &format!("{}", filtered_folders.len()), t.field, t.text_dim);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(egui::Button::new(RichText::new("↻ Refresh").size(12.0).color(t.text_dim)).frame(false))
                                    .clicked()
                                {
                                    state.last_scan = None;
                                }
                            });
                        });
                        ui.add_space(10.0);

                        if filtered_folders.is_empty() {
                            empty_card(ui, &t, "No images found in this folder yet. Drop any PNG, JPG, PSD, or WebP here to open it.");
                        } else {
                            render_card_grid(ui, &ctx, &t, &thumbs, &source, filtered_folders.len(), |i| {
                                let entry = filtered_folders[i];
                                CardMeta {
                                    path: entry.path.clone(),
                                    title: entry.name.clone(),
                                    subtitle: entry.folder_label.to_string(),
                                    badge: entry.ext.clone(),
                                    removable: false,
                                }
                            }, &mut pending_actions);
                        }
                    }

                    ui.add_space(16.0);
                });
            });
        });
    });

    ctx.data_mut(|d| d.insert_temp(home_state_id(), state));

    if let Some(theme) = switch_theme {
        app.set_theme(&ctx, theme);
    }
    if open_prefs {
        crate::prefs_ui::open_preferences(app, "integrations");
    }
    if open_ai {
        app.ui.nephclick_ai.open = true;
    }

    for action in pending_actions {
        if let StartAction::RevealRecent(path) = &action {
            reveal(app, path);
            continue;
        }
        if crate::home_recent_ui::act(app, &action) {
            continue;
        }
        if action == StartAction::New {
            crate::new_doc_ui::open(app);
        }
    }

    if !app.session.documents().is_empty()
        && !app.dialog_open()
        && !ctx.any_popup_open()
        && !overlay::any_open(&ctx, OpenFilter::Keys)
        && crate::window_keys::take_escape(&ctx)
    {
        app.ui.chrome.home = None;
    }
}

struct CardMeta {
    path: PathBuf,
    title: String,
    subtitle: String,
    badge: String,
    removable: bool,
}

fn render_card_grid(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    t: &crate::theme::Tokens,
    thumbs: &craft::ui::primitives::Thumbnails<ThumbKey>,
    source: &dyn craft::ui::primitives::ThumbSource<ThumbKey>,
    count: usize,
    meta_at: impl Fn(usize) -> CardMeta,
    actions: &mut Vec<StartAction>,
) {
    let avail_w = ui.available_width().max(240.0);
    let gap = 14.0;
    let card_w = 204.0_f32;
    let cols = ((avail_w + gap) / (card_w + gap)).floor().max(1.0) as usize;
    let actual_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).clamp(170.0, 248.0);
    let thumb_h = (actual_w * 0.64).round();
    let card_h = thumb_h + 62.0;

    let mut i = 0;
    while i < count {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for _ in 0..cols {
                if i >= count {
                    break;
                }
                let meta = meta_at(i);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(actual_w, card_h), Sense::click());
                let hovered = resp.hovered();
                let stroke = if hovered { Stroke::new(1.5, t.accent) } else { Stroke::new(1.0, t.card_border) };

                // Card container
                ui.painter().rect(rect, CornerRadius::same(16), t.card, stroke, StrokeKind::Inside);

                // Thumbnail area
                let thumb_rect = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::new(actual_w - 16.0, thumb_h - 8.0));
                ui.painter().rect_filled(thumb_rect, CornerRadius::same(10), t.field);

                let key = ThumbKey::Recent(meta.path.clone());
                let req = ThumbRequest::for_cell(actual_w, ctx.pixels_per_point());
                let tex = match thumbs.state(ctx, source, &key, &req, Priority::VISIBLE) {
                    TextureState::Ready(tex) => Some(tex),
                    TextureState::Loading { stand_in, .. } => stand_in,
                    _ => None,
                };
                if let Some(tex) = tex {
                    let w = tex.size.width.max(1) as f32;
                    let h = tex.size.height.max(1) as f32;
                    let scale = (thumb_rect.width() / w).min(thumb_rect.height() / h);
                    let size = Vec2::new(w * scale, h * scale);
                    let img_rect = Rect::from_center_size(thumb_rect.center(), size);
                    ui.painter().image(tex.id, img_rect, tex.uv(), Color32::WHITE);
                } else {
                    ui.painter().text(
                        thumb_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        &meta.badge,
                        FontId::proportional(13.0),
                        t.text_faint,
                    );
                }

                // Format pill badge top-right of thumbnail
                let badge_galley = ui.painter().layout_no_wrap(meta.badge.clone(), FontId::proportional(10.0), Color32::WHITE);
                let badge_size = badge_galley.size() + Vec2::new(10.0, 4.0);
                let badge_rect = Rect::from_min_size(
                    egui::pos2(thumb_rect.right() - badge_size.x - 6.0, thumb_rect.top() + 6.0),
                    badge_size,
                );
                ui.painter().rect_filled(badge_rect, CornerRadius::same(6), Color32::from_black_alpha(150));
                ui.painter().galley(badge_rect.min + Vec2::new(5.0, 2.0), badge_galley, Color32::WHITE);

                // Title & subtitle
                let title_pos = egui::pos2(rect.left() + 12.0, thumb_rect.bottom() + 8.0);
                let max_text_w = actual_w - 24.0;
                let truncated = truncate_label(&meta.title, 24);
                ui.painter().text(title_pos, egui::Align2::LEFT_TOP, truncated, FontId::proportional(13.0), t.text);
                ui.painter().text(
                    egui::pos2(rect.left() + 12.0, title_pos.y + 19.0),
                    egui::Align2::LEFT_TOP,
                    truncate_label(&meta.subtitle, (max_text_w / 7.0) as usize),
                    FontId::proportional(11.5),
                    t.text_dim,
                );

                if resp.clicked() {
                    actions.push(StartAction::OpenRecent(meta.path.clone()));
                }
                resp.context_menu(|ui| {
                    if ui.button("Open").clicked() {
                        actions.push(StartAction::OpenRecent(meta.path.clone()));
                        ui.close();
                    }
                    if ui.button("Reveal in Finder").clicked() {
                        actions.push(StartAction::RevealRecent(meta.path.clone()));
                        ui.close();
                    }
                    if meta.removable && ui.button("Remove from Recent").clicked() {
                        actions.push(StartAction::RemoveRecent(meta.path.clone()));
                        ui.close();
                    }
                });

                i += 1;
            }
        });
        ui.add_space(gap);
    }
}

fn rail_circle_btn(ui: &mut egui::Ui, glyph: &str, tooltip: &str, bg: Color32, fg: Color32, compact: bool) -> bool {
    let sz = if compact { 32.0 } else { 36.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(sz), Sense::click());
    let fill = if resp.hovered() && bg == Color32::TRANSPARENT {
        crate::theme::Tokens::get(ui.ctx()).hover
    } else {
        bg
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().circle_filled(rect.center(), sz * 0.5, fill);
    }
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, glyph, FontId::proportional(if compact { 13.5 } else { 15.0 }), fg);
    resp.on_hover_text(tooltip).clicked()
}

fn pill_badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    egui::Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).strong().color(fg));
        });
}

fn empty_card(ui: &mut egui::Ui, t: &crate::theme::Tokens, message: &str) {
    egui::Frame::NONE
        .fill(t.card)
        .stroke(Stroke::new(1.0, t.card_border))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(egui::Margin::symmetric(20, 24))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(message).size(13.0).color(t.text_dim));
        });
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let max_chars = max_chars.max(4);
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    }
}

/// Shows a recent file selected in the system file manager.
fn reveal(app: &mut NephpicApp, path: &Path) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(e) = craft::platform::open::reveal(path) {
        app.ui.status = e;
        app.ui.status_error = true;
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (app, path);
}

/// Shows Home over the open documents, or leaves it for them.
pub(crate) fn toggle_home(app: &mut NephpicApp) {
    let documents = app.session.documents().len();
    if documents == 0 {
        app.ui.chrome.reveal_home(0);
        return;
    }
    let auto = app.session.prefs().general.auto_show_home_screen;
    let up = app.ui.chrome.shows_home(documents, auto);
    app.ui.chrome.home = if up { None } else { Some(documents) };
}

/// What owned Escape before or after the UI ran.
pub(crate) fn home_escape_blocked(app: &NephpicApp, ctx: &egui::Context) -> bool {
    app.dialog_open()
        || ctx.any_popup_open()
        || ctx.text_edit_focused()
        || craft::ui::runtime::focus::keyboard_in_menu(ctx)
        || crate::screen_picker::busy(app)
        || crate::jobs_ui::foreground_save(app).is_some()
}

/// Takes only an unowned Home Escape, after dialogs, menus and text fields had their turn.
pub(crate) fn escape_home(app: &mut NephpicApp, ctx: &egui::Context, blocked_before: bool) -> bool {
    if blocked_before || home_escape_blocked(app, ctx) || !app.home_screen_up() || !crate::window_keys::take_escape(ctx) {
        return false;
    }
    app.ui.chrome.dismiss_home(app.session.documents().len());
    ctx.request_repaint();
    true
}

#[cfg(test)]
#[path = "start_screen/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../home_screen_escape_tests.rs"]
mod home_screen_escape_tests;
