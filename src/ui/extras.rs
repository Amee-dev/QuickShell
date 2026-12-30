use super::*;
use crate::{search::Item, settings::Settings};
use std::{io::Read, path::Path, sync::Arc};

pub(super) const KEYS: [&str; 3] = ["Ctrl + Alt + Space", "Alt + Space", "Ctrl + Shift + Space"];
const COLORS: [Color32; 6] = [
    MINT,
    MINT,
    Color32::from_rgb(108, 194, 255),
    legacy::ACCENT,
    Color32::from_rgb(255, 183, 110),
    Color32::from_rgb(255, 143, 174),
];
pub(super) struct Preferences {
    draft: Settings,
    theme: Theme,
    tab: usize,
    error: Option<&'static str>,
    drives: Vec<char>,
    cache_path: Option<String>,
}
pub(super) enum Action {
    Copy,
    Forget,
    Reveal,
    Admin,
    Preview,
}
pub(super) struct Preview {
    pub(super) item: Arc<Item>,
    text: String,
    info: String,
    copied: bool,
}
impl Preview {
    pub(super) fn new(item: Arc<Item>) -> Self {
        let path = &item.path;
        let mut info = String::new();
        let mut text = String::new();
        if let Ok(m) = path.symlink_metadata() {
            info = if m.is_dir() {
                "Folder".into()
            } else {
                format!(
                    "{} bytes   ·   {:.2} MiB",
                    m.len(),
                    m.len() as f64 / 1048576.
                )
            };
            if m.is_file() && !m.is_symlink() && text_type(path) {
                let mut buf = Vec::new();
                if std::fs::File::open(path)
                    .and_then(|f| f.take(12289).read_to_end(&mut buf))
                    .is_ok()
                    && !buf.contains(&0)
                {
                    if buf.len() > 12288 {
                        buf.truncate(12288);
                        info.push_str("   ·   First 12 KiB");
                    }
                    text = String::from_utf8_lossy(&buf).replace("\r\n", "\n");
                }
            }
        } else {
            info.push_str("Item unavailable");
        }
        Self {
            item,
            text,
            info,
            copied: false,
        }
    }
}
fn text_type(path: &Path) -> bool {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "txt"
            | "md"
            | "log"
            | "toml"
            | "json"
            | "yaml"
            | "yml"
            | "ini"
            | "xml"
            | "csv"
            | "rs"
            | "py"
            | "js"
            | "ts"
            | "cpp"
            | "c"
            | "h"
            | "css"
            | "html"
            | "sql"
            | "ps1"
            | "bat"
            | "java"
            | "go"
            | "sh"
    )
}
pub(super) fn actions(
    response: &Response,
    recent: bool,
    item: Arc<Item>,
    dest: &mut Option<(Action, Arc<Item>)>,
) {
    response.context_menu(|ui| {
        ui.spacing_mut().item_spacing.y = 3.;
        ui.set_min_width(164.);
        for (label, action) in [
            ("Preview     F3", Action::Preview),
            ("Copy path    Ctrl+Shift+P", Action::Copy),
            ("Show in Explorer", Action::Reveal),
            ("Run as administrator", Action::Admin),
            ("Forget this app", Action::Forget),
        ] {
            if matches!(action, Action::Forget) && !recent {
                continue;
            }
            if matches!(action, Action::Admin)
                && (item.kind != Kind::App
                    || !item
                        .path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("exe")))
            {
                continue;
            }
            if ui.button(label).clicked() {
                *dest = Some((action, item.clone()));
                ui.close();
            }
        }
    });
}
fn accent_for(theme: Theme, index: usize) -> Color32 {
    match index {
        0 => match theme {
            Theme::Classic => MINT,
            Theme::Dev => dev::GREEN,
            Theme::Legacy => legacy::ACCENT,
        },
        n => COLORS[n],
    }
}
fn section(ui: &mut Ui, title: &str, accent: Color32) {
    ui.label(
        RichText::new(title)
            .font(legacy::heading(14.))
            .color(accent),
    );
}
fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(13.).color(DIM));
}
pub(super) fn nav_button(ui: &mut Ui, title: &str, selected: bool, accent: Color32) -> bool {
    let text = RichText::new(title)
        .size(14.)
        .color(if selected { accent } else { LIGHT });
    let mut button = Button::new(text).stroke(Stroke::NONE).corner_radius(6);
    if selected {
        button = button.fill(accent.gamma_multiply(0.14));
    } else {
        button = button.frame_when_inactive(false);
    }
    ui.add_sized([ui.available_width(), 34.], button)
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
}

pub(super) fn sidebar(
    ctx: &Context,
    id: &'static str,
    title: &str,
    contents: impl FnOnce(&mut Ui),
) {
    SidePanel::left(id)
        .exact_width(172.)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::new()
                .inner_margin(14)
                .fill(Color32::from_rgb(14, 17, 23)),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            ui.add_space(6.);
            ui.label(RichText::new(title).font(legacy::heading(22.)).color(LIGHT));
            ui.add_space(12.);
            contents(ui);
        });
}

impl Preferences {
    fn search_page(&mut self, ui: &mut Ui, accent: Color32) {
        let s = &mut self.draft;
        section(ui, "Local drives", accent);
        ui.horizontal_wrapped(|ui| {
            for &d in &self.drives {
                let mut on = !s.ignored.contains(d);
                if ui.checkbox(&mut on, format!("{d}:")).changed() {
                    if on {
                        s.ignored.retain(|c| c != d);
                    } else {
                        s.ignored.push(d);
                    }
                }
            }
        });
        if self.drives.iter().all(|d| s.ignored.contains(*d)) {
            note(
                ui,
                "No drives selected. App shortcuts and known folders are still available.",
            );
        }
        ui.checkbox(
            &mut s.learn,
            "Use app launch counts to break ties in results",
        );
        ui.checkbox(
            &mut s.hide_on_open,
            "Hide QuickShell after opening a result",
        );
        ui.add_space(4.);
        ui.separator();
        ui.horizontal(|ui| {
            section(ui, "Excluded folders", accent);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Add folder…").clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_folder()
                    && !s.exclusions.contains(&p)
                {
                    s.exclusions.push(p);
                }
            });
        });
        if s.exclusions.is_empty() {
            note(
                ui,
                "Add a folder to skip it and its subfolders during indexing.",
            );
        }
        s.exclusions.retain(|p| {
            ui.horizontal(|ui| {
                let keep = !ui.small_button("Remove").clicked();
                ui.add(Label::new(p.display().to_string()).truncate());
                keep
            })
            .inner
        });
    }
    fn memory_page(&mut self, ui: &mut Ui, accent: Color32) {
        let s = &mut self.draft;
        section(ui, "File index", accent);
        ui.checkbox(&mut s.live, "Track file changes while the index is loaded");
        ui.checkbox(&mut s.cache, "Save a local index for faster reopening");
        note(
            ui,
            if s.cache {
                "QuickShell saves paths and sizes in Local AppData. File contents stay out of the index."
            } else {
                "Saving removes the local cache. The next launch will scan your drives."
            },
        );
        if s.cache
            && let Some(path) = &self.cache_path
        {
            ui.add(
                Label::new(RichText::new(path).monospace().size(11.).color(DIM))
                    .truncate()
                    .selectable(true),
            );
        }
        ui.add_space(4.);
        ui.separator();
        section(ui, "Release memory after hiding", accent);
        ui.horizontal_wrapped(|ui| {
            for (n, label) in [
                (0, "Immediately"),
                (30, "30 sec"),
                (120, "2 min"),
                (600, "10 min"),
            ] {
                ui.selectable_value(&mut s.idle, n, label);
            }
        });
        note(
            ui,
            "Shorter delays free RAM sooner. A longer delay keeps search ready when you reopen QuickShell.",
        );
    }
    fn appearance_page(&mut self, ui: &mut Ui, accent: Color32) {
        let s = &mut self.draft;
        section(ui, "Layout", accent);
        ui.horizontal(|ui| {
            for t in [Theme::Classic, Theme::Legacy, Theme::Dev] {
                ui.selectable_value(&mut self.theme, t, t.name());
            }
        });
        section(ui, "Accent", accent);
        ui.horizontal_wrapped(|ui| {
            for (i, title) in ["Theme", "Mint", "Sky", "Lilac", "Amber", "Rose"]
                .iter()
                .enumerate()
            {
                ui.selectable_value(
                    &mut s.accent,
                    i,
                    RichText::new(*title).color(if i == 0 { LIGHT } else { COLORS[i] }),
                );
            }
        });
        section(ui, "Interface scale", accent);
        ui.horizontal(|ui| {
            for n in [90, 100, 110, 125] {
                ui.selectable_value(&mut s.scale, n, format!("{n}%"));
            }
        });
        ui.add_space(6.);
        let color = accent_for(self.theme, s.accent);
        let (sample, font, fill) = match self.theme {
            Theme::Dev => ("$  notepad", dev::mono(16.), Color32::from_rgb(10, 14, 16)),
            Theme::Classic => ("Search    Notepad", FontId::proportional(16.), PANEL),
            Theme::Legacy => ("Notepad", legacy::heading(17.), legacy::FAINT),
        };
        Frame::new()
            .fill(fill)
            .corner_radius(8)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let mut font = font;
                    font.size *= s.scale as f32 / 100.;
                    ui.label(RichText::new(sample).font(font).color(color));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        note(ui, "Preview");
                    });
                });
            });
    }
    fn shortcuts_page(&mut self, ui: &mut Ui, accent: Color32) {
        let s = &mut self.draft;
        section(ui, "Show QuickShell", accent);
        ui.horizontal_wrapped(|ui| {
            for (i, k) in KEYS.iter().enumerate() {
                ui.selectable_value(&mut s.shortcut, i, *k);
            }
        });
        ui.separator();
        Grid::new("shortcut-list")
            .spacing([28., 7.])
            .show(ui, |ui| {
                for (keys, action) in [
                    ("Ctrl + ,", "Settings"),
                    ("F1", "Help"),
                    ("F3", "Preview"),
                    ("F5", "Refresh index"),
                    ("F8", "Switch theme"),
                    ("Ctrl + O", "Choose or reset location"),
                    ("Ctrl + Enter", "Reveal in Explorer"),
                    ("Ctrl + Shift + P", "Copy selected path"),
                    ("Ctrl + Q", "Quit QuickShell"),
                ] {
                    ui.label(RichText::new(keys).monospace().color(accent));
                    ui.label(action);
                    ui.end_row();
                }
            });
    }
}
impl Launcher {
    pub(super) fn accent(&self) -> Color32 {
        accent_for(self.theme, self.engine.settings.accent)
    }
    pub(super) fn perform(&mut self, ctx: &Context) {
        if let Some((action, item)) = self.action.take() {
            match action {
                Action::Copy => self.copy_result(ctx, item.path.display().to_string()),
                Action::Forget => {
                    self.history.forget(&item);
                    self.search();
                    if self.history.save().is_err() {
                        self.message = Some("Could not save recent apps.");
                    }
                }
                Action::Preview => self.preview = Some(Preview::new(item)),
                Action::Reveal => self.launch(ctx, item, true, false),
                Action::Admin => self.launch(ctx, item, false, true),
            }
        }
    }
    pub(super) fn answer_row(&self, ui: &mut Ui) {
        let Some(a) = &self.answer else {
            return;
        };
        ui.add_space(8.);
        let color = if a.valid {
            self.accent()
        } else {
            Color32::LIGHT_RED
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(a.label).size(12.).monospace().color(color));
            if a.valid {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Copy   Enter").clicked() {
                        ui.ctx().copy_text(a.value.clone());
                    }
                });
            }
        });
        ui.add_space(8.);
        ui.label(
            RichText::new(&a.value)
                .monospace()
                .size(if a.value.len() > 32 { 18. } else { 22. })
                .color(LIGHT),
        );
    }
    pub(super) fn preferences(&mut self) {
        let drives = windows::default_roots()
            .iter()
            .filter(|p| p.parent().is_none())
            .filter_map(|p| p.to_str()?.chars().next())
            .collect();
        self.prefs = Some(Preferences {
            draft: self.engine.settings.clone(),
            theme: self.theme,
            tab: 0,
            error: None,
            drives,
            cache_path: windows::cache_path().map(|p| p.display().to_string()),
        });
        self.pending_enter = None;
    }
    pub(super) fn detail_panel(&mut self, ctx: &Context) {
        let mut close = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let accent = self.accent();
        let desired = vec2(710., 472.);
        if (ctx.content_rect().size() - desired).length() > 1. {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(desired));
        }
        if let Some(p) = &mut self.preview {
            CentralPanel::default()
                .frame(Frame::new().fill(BG).inner_margin(20))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = vec2(10., 8.);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("File preview")
                                .font(legacy::heading(20.))
                                .color(LIGHT),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            close |= ui.button("Back   Esc").clicked();
                            if ui
                                .button(if p.copied { "Copied" } else { "Copy path" })
                                .clicked()
                            {
                                ctx.copy_text(p.item.path.display().to_string());
                                p.copied = true;
                            }
                        });
                    });
                    ui.separator();
                    ui.add(
                        Label::new(RichText::new(&p.item.title).strong().color(accent)).truncate(),
                    );
                    ui.add(
                        Label::new(p.item.path.display().to_string())
                            .truncate()
                            .selectable(true),
                    );
                    ui.label(RichText::new(&p.info).color(DIM));
                    ui.separator();
                    ScrollArea::both()
                        .id_salt(("preview", &p.item.path))
                        .show(ui, |ui| {
                            if p.text.is_empty() {
                                ui.label("No plain text preview for this item.");
                            } else {
                                ui.add(
                                    Label::new(RichText::new(&p.text).monospace().color(LIGHT))
                                        .selectable(true),
                                );
                            }
                        });
                });
            if close {
                self.preview = None;
                ctx.request_repaint();
            }
            return;
        }
        let Some(pref) = &mut self.prefs else {
            return;
        };
        let mut save = ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::S));
        let pages = [
            "Search",
            "Index & memory",
            "Appearance",
            "Shortcuts",
            "Commands",
        ];
        let step = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if step(Key::ArrowRight) {
            pref.tab = (pref.tab + 1) % pages.len();
        }
        if step(Key::ArrowLeft) {
            pref.tab = (pref.tab + pages.len() - 1) % pages.len();
        }
        sidebar(ctx, "settings-nav", "Settings", |ui| {
            for (i, title) in pages.iter().enumerate() {
                if nav_button(ui, title, pref.tab == i, accent) {
                    pref.tab = i;
                }
            }
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                ui.label(
                    RichText::new(concat!("QuickShell   ", env!("CARGO_PKG_VERSION")))
                        .size(12.)
                        .color(DIM),
                );
                if nav_button(ui, "Help     F1", false, accent) {
                    self.help = Some(Default::default());
                    ctx.request_repaint();
                }
            });
        });
        let dirty = |p: &Preferences| p.theme != self.theme || p.draft != self.engine.settings;
        TopBottomPanel::bottom("settings-actions")
            .exact_height(60.)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(20, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if let Some(error) = pref.error {
                        ui.colored_label(Color32::LIGHT_RED, error);
                    } else if dirty(pref) {
                        if ui.button("Undo changes").clicked() {
                            pref.draft = self.engine.settings.clone();
                            pref.theme = self.theme;
                            pref.error = None;
                        }
                    } else {
                        ui.label(
                            RichText::new("Left / Right   Sections")
                                .size(12.)
                                .color(DIM),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let button = Button::new(RichText::new("Save   Ctrl+S").strong().color(BG))
                            .fill(accent)
                            .min_size(vec2(112., 32.));
                        save |= ui.add_enabled(dirty(pref), button).clicked();
                        close |= ui
                            .add_sized(
                                [94., 32.],
                                Button::new(if dirty(pref) {
                                    "Cancel   Esc"
                                } else {
                                    "Back   Esc"
                                }),
                            )
                            .clicked();
                    });
                });
            });
        CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(22))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(8., 10.);
                ui.spacing_mut().button_padding = vec2(9., 6.);
                ui.visuals_mut().selection.bg_fill = accent.gamma_multiply(0.22);
                ui.visuals_mut().override_text_color = Some(LIGHT);
                ui.visuals_mut().widgets.inactive.fg_stroke.color = accent;
                ui.label(RichText::new(pages[pref.tab]).font(legacy::heading(21.)).color(LIGHT));
                ui.add_space(4.);
                ScrollArea::vertical()
                    .id_salt(("settings", pref.tab))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match pref.tab {
                            0 => pref.search_page(ui, accent),
                            1 => pref.memory_page(ui, accent),
                            2 => pref.appearance_page(ui, accent),
                            3 => pref.shortcuts_page(ui, accent),
                            _ => {
                                let s = &mut pref.draft;
                                section(ui, "Local shells", accent);
                                ui.checkbox(&mut s.commands, "Enable CMD and PowerShell in every theme");
                                note(ui, "Start with cmd or ps followed by a space. Enter runs the command with your Windows permissions.");
                                ui.add_space(4.);
                                ui.separator();
                                section(ui, "Command history", accent);
                                ui.add_enabled_ui(s.commands, |ui| {
                                    ui.checkbox(&mut s.recall, "Remember up to 30 commands until exit");
                                });
                                note(ui, "Arguments can contain sensitive information. Turning off commands or history clears the list when you save.");
                                let clear = Button::new(format!("Clear history now ({})", self.recall.len()));
                                if ui.add_enabled(!self.recall.is_empty(), clear).clicked() {
                                    self.recall.clear();
                                    self.cursor = None;
                                    self.draft.clear();
                                }
                            }
                        }
                    });
            });
        if save && !dirty(pref) {
            close = true;
            save = false;
        }
        if save && let Some(mut prefs) = self.prefs.take() {
            let old = &self.engine.settings;
            let s = &prefs.draft;
            let change_key = s.shortcut != old.shortcut;
            if change_key && !self.tray.register(s.shortcut) {
                self.tray.register(old.shortcut);
                prefs.tab = 3;
                prefs.error = Some("Shortcut already in use.");
                self.prefs = Some(prefs);
                return;
            }
            if s.save().is_err() {
                if change_key {
                    self.tray.register(old.shortcut);
                }
                prefs.error = Some("Could not write settings.");
                self.prefs = Some(prefs);
                return;
            }
            let rebuild = s.live != old.live
                || s.cache != old.cache
                || s.exclusions != old.exclusions
                || s.ignored != old.ignored;
            if !s.recall || !s.commands {
                self.draft.clear();
                self.recall.clear();
                self.cursor = None;
            }
            if s.commands != old.commands {
                self.console.clear();
            }
            ctx.set_zoom_factor(s.scale as f32 / 100.);
            self.engine.settings = prefs.draft;

            if rebuild {
                self.engine.scan(self.scope.clone());
            }
            if self.theme != prefs.theme {
                self.switch_theme(ctx, prefs.theme);
            } else {
                self.search();
            }
            if rebuild
                && let Some(p) = windows::cache_path()
                && !self.engine.settings.cache
            {
                for path in [p.with_extension("partial"), p] {
                    if let Err(e) = std::fs::remove_file(path)
                        && e.kind() != std::io::ErrorKind::NotFound
                    {
                        self.message = Some("Could not remove cache file.");
                    }
                }
            }
            close = true;
        }
        if close {
            self.preview = None;
            self.prefs = None;
            ctx.request_repaint();
        }
    }
}
