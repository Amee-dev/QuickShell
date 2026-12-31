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
    pub(super) draft: Settings,
    recording: bool,
    focus_alias: bool,
    hex: String,
    colors_open: bool,
    color_slot: usize,
    color_hex: String,
    pub(super) theme: Theme,
    pub(super) tab: usize,
    error: Option<&'static str>,
    drives: Vec<char>,
}
pub(super) enum Action {
    File(windows::desktop::Op),
    Pin,
    Alias,
    Browse,
    Terminal(bool),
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
        if windows::registered(path) {
            info = "Packaged Windows app".into();
        } else if let Ok(m) = path.symlink_metadata() {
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
    settings: &Settings,
    item: Arc<Item>,
    dest: &mut Option<(Action, Arc<Item>)>,
) {
    response.context_menu(|ui| {
        ui.spacing_mut().item_spacing.y = 3.;
        ui.set_min_width(164.);
        let pinned = settings
            .links
            .iter()
            .any(|l| l.pinned && l.item.path == item.path);
        for (label, action) in [
            (if pinned { "Unpin" } else { "Pin to home" }, Action::Pin),
            ("Edit alias…", Action::Alias),
            ("Browse folder", Action::Browse),
            ("Preview     F3", Action::Preview),
            ("Copy path    Ctrl+Shift+P", Action::Copy),
            ("Show in Explorer", Action::Reveal),
            ("Open CMD here", Action::Terminal(false)),
            ("Open PowerShell here", Action::Terminal(true)),
            ("Run as administrator", Action::Admin),
            ("Forget this app", Action::Forget),
            ("Rename…", Action::File(windows::desktop::Op::Rename)),
            ("Copy to folder…", Action::File(windows::desktop::Op::Copy)),
            ("Move to folder…", Action::File(windows::desktop::Op::Move)),
            (
                "Move to Recycle Bin…",
                Action::File(windows::desktop::Op::Recycle),
            ),
        ] {
            if matches!(action, Action::File(_))
                && (!item.path.is_absolute()
                    || item.path.file_name().is_none()
                    || item.kind == Kind::App)
            {
                continue;
            }
            if matches!(action, Action::Browse) && item.kind != Kind::Folder {
                continue;
            }
            if windows::registered(&item.path)
                && matches!(action, Action::Terminal(_) | Action::Admin)
            {
                continue;
            }
            if matches!(action, Action::Terminal(_)) && !settings.commands {
                continue;
            }
            if matches!(action, Action::Forget) && (!recent || pinned || item.kind != Kind::App) {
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
fn accent_for(theme: Theme, s: &Settings) -> Color32 {
    match s.accent {
        6 => {
            // Keep accent text legible against each dark layout.
            let [r, g, b] = s.rgb.map(f32::from);
            let luminance = 0.213 * r + 0.715 * g + 0.072 * b;
            let lift = ((135. - luminance) / (255. - luminance).max(1.)).clamp(0., 1.);
            let channel = |c: f32| (c + (255. - c) * lift).round() as u8;
            Color32::from_rgb(channel(r), channel(g), channel(b))
        }
        0 => match theme {
            Theme::Classic => MINT,
            Theme::Dev => dev::GREEN,
            Theme::Legacy => legacy::ACCENT,
        },
        n => COLORS[n],
    }
}
// Share the launcher's glass, adding contrast only where controls need it.
fn settings_finish(theme: Theme, s: &Settings) -> Option<GlassFrame> {
    theme
        .glass(s)
        .then(|| GlassFrame::new(theme, accent_for(theme, s), s))
}

fn color_panel(
    ui: &mut Ui,
    theme: Theme,
    p: &mut crate::settings::Palette,
    slot: &mut usize,
    hex: &mut String,
    accent: Color32,
) {
    use crate::settings::{Palette, parse_color};
    let defaults = match theme {
        Theme::Classic => [BG, accent, LIGHT, SELECT],
        Theme::Legacy => [
            Color32::from_rgb(23, 23, 32),
            accent,
            legacy::INK,
            legacy::ACTIVE,
        ],
        Theme::Dev => [
            Color32::from_rgb(10, 14, 16),
            accent,
            dev::TEXT,
            Color32::from_rgb(22, 55, 45),
        ],
    };
    ui.horizontal_wrapped(|ui| {
        for (name, bg, icons, ink, sel) in [
            (
                "Ocean",
                [7, 23, 38],
                [89, 218, 255],
                [204, 242, 255],
                [19, 53, 82],
            ),
            (
                "Pine",
                [11, 26, 21],
                [125, 243, 169],
                [209, 255, 220],
                [20, 56, 36],
            ),
            (
                "Plum",
                [31, 16, 37],
                [244, 155, 235],
                [255, 222, 252],
                [73, 33, 80],
            ),
            (
                "Ember",
                [31, 20, 16],
                [255, 176, 98],
                [255, 236, 204],
                [77, 36, 17],
            ),
        ] {
            if ui
                .button(RichText::new(name).color(Color32::from_rgb(icons[0], icons[1], icons[2])))
                .clicked()
            {
                *p = Palette {
                    background: Some(bg),
                    icons: Some(icons),
                    text: Some(ink),
                    selection: Some(sel),
                };
            }
        }
        if ui
            .button("Reset colors")
            .on_hover_text("Restore this layout's colors")
            .clicked()
        {
            *p = Palette::default();
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (i, label) in ["Background", "UI icons", "Text", "Selection"]
            .iter()
            .enumerate()
        {
            ui.selectable_value(slot, i, *label);
        }
    });
    let current = match *slot {
        0 => &mut p.background,
        1 => &mut p.icons,
        2 => &mut p.text,
        _ => &mut p.selection,
    };
    ui.horizontal(|ui| {
        let [r, g, b, _] = defaults[*slot].to_array();
        let mut rgb = current.unwrap_or([r, g, b]);
        if ui.color_edit_button_srgb(&mut rgb).changed() {
            *current = Some(rgb);
        }
        let id = ui.id().with(("color-hex", *slot));
        if !ui.memory(|m| m.has_focus(id)) {
            use std::fmt::Write;
            let [r, g, b] = rgb;
            hex.clear();
            let _ = write!(hex, "#{r:02X}{g:02X}{b:02X}");
        }
        if ui
            .add(
                TextEdit::singleline(hex)
                    .id(id)
                    .desired_width(82.)
                    .char_limit(7),
            )
            .changed()
            && let Some(rgb) = parse_color(hex)
        {
            *current = Some(rgb);
        }
        if ui
            .add_enabled(current.is_some(), Button::new("Default"))
            .clicked()
        {
            *current = None;
        }
        if *slot != 0 && ui.button("Use accent").clicked() {
            let [r, g, b, _] = accent.to_array();
            *current = Some([r, g, b]);
        }
    });
    let icon = p.icon().unwrap_or(accent);
    let ink = p.ink(defaults[2]);
    let bg = p.bg(defaults[0]);
    let selected = p.selected().unwrap_or(defaults[3]);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 8, bg);
    let row = rect.shrink(7.);
    painter.rect_filled(row, 6, selected);
    let c = row.left_center();
    let center = c + vec2(23., 0.);
    match theme {
        Theme::Legacy => {
            legacy::q_logo(painter, center, icon, p.icon().unwrap_or(legacy::INK));
            legacy::glyph(painter, center + vec2(36., 0.), 0, icon);
        }
        Theme::Classic => legacy::glyph(painter, center, 0, icon),
        Theme::Dev => {
            painter.text(center, Align2::CENTER_CENTER, ">_", dev::mono(16.), icon);
        }
    }
    painter.text(
        c + vec2(if theme == Theme::Legacy { 82. } else { 46. }, 0.),
        Align2::LEFT_CENTER,
        if theme == Theme::Dev {
            "notepad"
        } else {
            "Notepad"
        },
        if theme == Theme::Dev {
            dev::mono(15.)
        } else {
            legacy::heading(16.)
        },
        ink,
    );
    painter.text(
        row.right_center() - vec2(12., 0.),
        Align2::RIGHT_CENTER,
        theme.name(),
        FontId::proportional(13.),
        ink,
    );
    note(
        ui,
        if *slot == 1 {
            "UI icons change launcher symbols only. Apps and files keep their Windows icons."
        } else {
            "Colors are saved per layout. Bright backgrounds and dark text are adjusted for contrast."
        },
    );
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
    fill: Color32,
    contents: impl FnOnce(&mut Ui),
) {
    SidePanel::left(id)
        .exact_width(172.)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::new().inner_margin(14).fill(fill))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            ui.add_space(6.);
            ui.label(RichText::new(title).font(legacy::heading(22.)).color(LIGHT));
            ui.add_space(12.);
            contents(ui);
        });
}

pub(super) fn shortcut_name(slot: usize) -> String {
    if let Some(s) = KEYS.get(slot) {
        return s.to_string();
    }
    let mut label = String::new();
    for (flag, name) in [(2, "Ctrl"), (1, "Alt"), (4, "Shift")] {
        if slot >> 8 & flag != 0 {
            label.push_str(name);
            label.push_str(" + ");
        }
    }
    match slot as u8 {
        32 => label.push_str("Space"),
        n @ 112..=122 => label.push_str(&format!("F{}", n - 111)),
        c => label.push(c as char),
    }
    label
}

pub(super) fn recorded(key: Key, m: Modifiers) -> Option<usize> {
    let mods = usize::from(m.alt) | usize::from(m.ctrl) << 1 | usize::from(m.shift) << 2;
    let name = key.name();
    let vk = match key {
        Key::Space => 32,
        _ if name.len() == 1 => name.as_bytes()[0].to_ascii_uppercase() as usize,
        _ => 111 + name.strip_prefix('F')?.parse::<usize>().ok()?,
    };
    let slot = mods << 8 | vk;
    (mods & 3 != 0 && crate::settings::valid_hotkey(slot)).then_some(match slot {
        0x320 => 0,
        0x120 => 1,
        0x620 => 2,
        _ => slot,
    })
}
fn diagnostics(ui: &mut Ui, ix: &crate::search::Index, scanning: bool, accent: Color32) {
    section(ui, "Index diagnostics", accent);
    if scanning {
        note(ui, "Indexing…");
        return;
    }
    let source = if ix.restored {
        "Cache + verification"
    } else {
        "Full scan"
    };
    ui.label(format!(
        "{source}   ·   {} ms   ·   {} entries",
        ix.elapsed_ms, ix.count
    ));
    ui.horizontal_wrapped(|ui| {
        for (i, n) in ix.drive_counts().into_iter().enumerate() {
            if n > 0 {
                ui.label(
                    RichText::new(format!("{}:  {n}", (b'A' + i as u8) as char))
                        .monospace()
                        .color(accent),
                );
            }
        }
    });
    if ix.restored {
        note(
            ui,
            "Skipped paths from previous sessions are not cached. Press F5 in the launcher for a fresh report.",
        );
    }
    ui.label(format!(
        "{} skipped this session (first 16 shown)",
        ix.skipped
    ));
    for issue in &ix.issues {
        ui.add(
            Label::new(RichText::new(issue.as_ref()).color(DIM))
                .wrap()
                .selectable(true),
        );
    }
}

impl Preferences {
    fn reset_page(&mut self) {
        let defaults = Settings::default();
        let s = &mut self.draft;
        self.error = None;
        self.recording = false;
        match self.tab {
            0 => {
                s.learn = defaults.learn;
                s.hide_on_open = defaults.hide_on_open;
                s.exclusions.clear();
                s.ignored.clear();
            }
            1 => {
                s.live = defaults.live;
                s.cache = defaults.cache;
                s.portable = defaults.portable;
                s.idle = defaults.idle;
            }
            2 => {
                s.palettes = defaults.palettes;
                s.accent = 0;
                s.scale = 100;
                s.rgb = defaults.rgb;
                s.compact = false;
                s.pointer = defaults.pointer;
                s.glass_classic = false;
                s.glass_legacy = false;
                s.reset_glass_finish();
                self.theme = Theme::default();
            }
            3 => s.shortcut = 0,
            4 => {
                s.commands = defaults.commands;
                s.recall = defaults.recall;
            }
            _ => {}
        }
    }
    fn links_page(&mut self, ui: &mut Ui, accent: Color32) {
        section(ui, "Pinned items & aliases", accent);
        note(
            ui,
            "Right-click a result to add it here. Type an alias and press Enter to open its target. Pins appear above recent apps.",
        );
        if self.draft.links.is_empty() {
            note(ui, "No saved items yet.");
        }
        let mut remove = None;
        for (i, l) in self.draft.links.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.checkbox(&mut l.pinned, "Pin");
                    ui.add(Label::new(RichText::new(&l.item.title).strong()).truncate());
                });
                ui.add(
                    Label::new(
                        RichText::new(l.item.path.display().to_string())
                            .small()
                            .color(DIM),
                    )
                    .truncate(),
                );
                ui.horizontal(|ui| {
                    ui.label("Alias");
                    let field = ui.add(
                        TextEdit::singleline(&mut l.alias)
                            .hint_text("Optional")
                            .char_limit(32)
                            .desired_width(170.),
                    );
                    if i == 0 && self.focus_alias {
                        field.request_focus();
                        self.focus_alias = false;
                    }
                    if ui.button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            self.draft.links.remove(i);
        }
    }
    fn validate_links(&self) -> Option<&'static str> {
        let mut pins = 0;
        for (i, l) in self.draft.links.iter().enumerate() {
            pins += usize::from(l.pinned);
            if pins > 10 {
                return Some("Pin up to 10 items.");
            }
            if !l.alias.is_empty() {
                if self
                    .draft
                    .shortcuts
                    .iter()
                    .any(|e| e.name.eq_ignore_ascii_case(&l.alias))
                {
                    return Some("Name already used by a saved shortcut.");
                }
                if !crate::settings::valid_alias(&l.alias) {
                    return Some("Use a name like games or vs-code.");
                }
                if self.draft.links[..i]
                    .iter()
                    .any(|v| v.alias.eq_ignore_ascii_case(&l.alias))
                {
                    return Some("Alias already in use.");
                }
            }
        }
        None
    }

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
        ui.checkbox(
            &mut s.portable,
            "Portable mode · keep the cache beside QuickShell in Data",
        );
        note(
            ui,
            if s.cache {
                "The cache stores names, paths, sizes and dates. Switching locations leaves the previous cache in place."
            } else {
                "Saving removes the local cache. The next launch will scan your drives."
            },
        );
        if s.cache
            && let Some(path) = windows::index_file(s.portable).map(|p| p.display().to_string())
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

        ui.horizontal(|ui| {
            for t in [Theme::Classic, Theme::Legacy, Theme::Dev] {
                ui.selectable_value(&mut self.theme, t, t.name());
            }
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.colors_open, false, "Layout & accent");
            ui.selectable_value(&mut self.colors_open, true, "Colors");
        });
        if self.colors_open {
            let theme = self.theme;
            let p = &mut s.palettes[theme.slot()];
            ui.push_id(theme.slot(), |ui| {
                color_panel(
                    ui,
                    theme,
                    p,
                    &mut self.color_slot,
                    &mut self.color_hex,
                    accent,
                )
            });
            return;
        }
        match self.theme {
            Theme::Classic => {
                ui.checkbox(&mut s.glass_classic, "Glass for Classic");
            }
            Theme::Legacy => {
                ui.checkbox(&mut s.glass_legacy, "Glass for Legacy");
            }
            Theme::Dev => {}
        }
        if self.theme.glass(s) {
            ui.horizontal(|ui| {
                ui.label("Opacity");
                ui.spacing_mut().slider_width = 150.;
                ui.add(
                    Slider::new(&mut s.glass_opacity, crate::settings::GLASS_OPACITY)
                        .suffix("%")
                        .clamping(SliderClamping::Always),
                )
                .on_hover_text("Lower for clearer glass, higher for a darker background.");
                ui.checkbox(&mut s.glass_blur, "Blur")
                    .on_hover_text("Use Windows acrylic instead of clear glass.");
                if ui.small_button("Default").clicked() {
                    s.reset_glass_finish();
                }
            });
            ui.horizontal(|ui| {
                ui.add_sized([44., 18.], Label::new("Fog"));
                ui.spacing_mut().slider_width = 150.;
                ui.add(Slider::new(&mut s.glass_fog, 0..=100).suffix("%"))
                    .on_hover_text("Softens background contrast with a cool tint. Windows sets the blur radius.");
                ui.label(RichText::new("Clear to frosted").size(13.).color(DIM));
            });
        }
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
        ui.horizontal(|ui| {
            ui.selectable_value(&mut s.accent, 6, "Custom");
            if ui.color_edit_button_srgb(&mut s.rgb).changed() {
                s.accent = 6;
                self.hex.clear();
            }
            let [r, g, b] = s.rgb;
            let id = ui.id().with("hex");
            if !ui.memory(|m| m.has_focus(id)) {
                self.hex = format!("#{r:02X}{g:02X}{b:02X}");
            }
            let edit = ui.add(
                TextEdit::singleline(&mut self.hex)
                    .id(id)
                    .desired_width(84.)
                    .char_limit(7),
            );
            let v = self.hex.trim_start_matches('#');
            if edit.changed()
                && v.len() == 6
                && let Ok(n) = u32::from_str_radix(v, 16)
            {
                s.rgb = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
                s.accent = 6;
            }
        });
        if s.accent == 6 && accent_for(self.theme, s).to_array()[..3] != s.rgb {
            note(ui, "Dark accent lifted for readability.");
        }
        ui.checkbox(&mut s.compact, "Compact result rows");
        ui.checkbox(
            &mut s.pointer,
            "Open on pointer monitor (off uses active window)",
        );
        section(ui, "Interface scale", accent);
        ui.horizontal(|ui| {
            for n in [90, 100, 110, 125] {
                ui.selectable_value(&mut s.scale, n, format!("{n}%"));
            }
        });
        ui.add_space(6.);
        let color = accent_for(self.theme, s);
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
        ui.horizontal(|ui| {
            if ui
                .button(if self.recording {
                    "Cancel recording"
                } else {
                    "Record shortcut"
                })
                .clicked()
            {
                self.recording = !self.recording;
                self.error = None;
            }
            if self.recording {
                note(
                    ui,
                    "Press Ctrl or Alt with a letter, digit, Space or F1–F11.",
                );
            } else if s.shortcut > 2 {
                ui.colored_label(accent, shortcut_name(s.shortcut));
            }
        });
        Grid::new("shortcut-list")
            .spacing([28., 2.])
            .show(ui, |ui| {
                for (keys, action) in [
                    ("Ctrl + K", "Quick actions"),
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
        accent_for(self.theme, &self.engine.settings)
    }
    pub(super) fn perform(&mut self, ctx: &Context) {
        if let Some((action, item)) = self.action.take() {
            match action {
                Action::File(op) => self.start_file(op, item.path.clone()),
                Action::Pin => self.toggle_pin(item),
                Action::Alias => {
                    self.preferences();
                    let p = self.prefs.as_mut().unwrap();
                    p.tab = 5;
                    p.focus_alias = true;
                    let links = &mut p.draft.links;
                    if let Some(i) = links.iter().position(|l| l.item.path == item.path) {
                        let l = links.remove(i);
                        links.insert(0, l);
                    } else if links.len() < 64 {
                        links.insert(
                            0,
                            crate::settings::Link {
                                item,
                                alias: String::new(),
                                pinned: false,
                            },
                        );
                    } else {
                        p.error = Some("Remove a saved item first.");
                    }
                }
                Action::Browse => self.browse_folder(ctx, &item.path),
                Action::Terminal(ps) => {
                    if self.engine.settings.commands && windows::terminal(&item.path, ps).is_err() {
                        self.message = Some("Cannot open terminal here.");
                    }
                }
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
    pub(super) fn answer_row(&mut self, ui: &mut Ui) {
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
                    if ui
                        .button(if self.intent.is_some() {
                            "Open   Enter"
                        } else {
                            "Copy   Enter"
                        })
                        .clicked()
                    {
                        self.answer_clicked = true;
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
            recording: false,
            focus_alias: false,
            hex: String::new(),
            colors_open: false,
            color_slot: 0,
            color_hex: String::new(),
            theme: self.theme,
            tab: 0,
            error: None,
            drives,
        });
        self.pending_enter = None;
    }
    pub(super) fn capture_hotkey(&mut self, ctx: &Context) -> bool {
        let Some(p) = self.prefs.as_mut().filter(|p| p.recording) else {
            return false;
        };
        let pressed = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            })
        });
        if let Some((key, m)) = pressed {
            if key != Key::Escape {
                if let Some(n) = recorded(key, m) {
                    p.draft.shortcut = n;
                    p.error = None;
                } else {
                    p.error = Some("Use Ctrl or Alt with a key.");
                }
            }
            p.recording = false;
            ctx.request_repaint();
            return true;
        }
        false
    }
    pub(super) fn detail_panel(&mut self, ctx: &Context) {
        let mut close = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if close && Popup::is_any_open(ctx) {
            Popup::close_all(ctx);
            close = false;
        }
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
            "Pins & aliases",
            "Diagnostics",
        ];
        let step = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let navigate = !ctx.wants_keyboard_input() && !Popup::is_any_open(ctx);
        if navigate && !pref.recording && step(Key::ArrowRight) {
            pref.tab = (pref.tab + 1) % pages.len();
        }
        if navigate && !pref.recording && step(Key::ArrowLeft) {
            pref.tab = (pref.tab + pages.len() - 1) % pages.len();
        }
        let accent = accent_for(pref.theme, &pref.draft);
        let colors = pref.theme.colors(&pref.draft);
        let glass = settings_finish(pref.theme, &pref.draft);
        self.glass_frame = glass;
        let contrast = glass.map_or(0, |g| {
            // On very clear backgrounds retain a dark backing for small labels.
            let target: u8 = if g.blur { 140 } else { 185 };
            let a = g.colors[0].a();
            ((target.saturating_sub(a) as u16 * 255) / (255 - u16::from(a)).max(1)) as u8
        });
        let rail = if glass.is_some() {
            Color32::from_black_alpha(contrast.max(70))
        } else {
            colors.rail(Color32::from_rgb(14, 17, 23))
        };
        sidebar(ctx, "settings-nav", "Settings", rail, |ui| {
            for (i, title) in pages.iter().enumerate() {
                if nav_button(ui, title, pref.tab == i, accent) {
                    pref.tab = i;
                    pref.recording = false;
                    pref.error = None;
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
                    .fill(if glass.is_some() {
                        Color32::from_black_alpha(contrast.max(48))
                    } else {
                        colors.raised(BG)
                    })
                    .inner_margin(Margin::symmetric(20, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if pref.error.is_none() && pref.tab < 5 && ui.button("Reset section").clicked()
                    {
                        pref.reset_page();
                    }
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
        let body = if glass.is_some() {
            Color32::from_black_alpha(contrast)
        } else {
            colors.bg(BG)
        };
        CentralPanel::default()
            .frame(Frame::new().fill(body).inner_margin(22))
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
                            5=>pref.links_page(ui,accent),
                            6=>{
 if let Some(bytes)=windows::desktop::memory(){ui.label(format!("Working set   {:.1} MiB", bytes as f64/1048576.));}
 if let Some(t)=self.engine.latency {ui.label(format!("Last search   {:.2} ms including UI delivery",t.as_secs_f64()*1000.));}
 if let Some(size)=windows::index_file(self.engine.settings.portable).and_then(|p|p.metadata().ok()){ui.label(format!("Index on disk   {:.1} MiB",size.len() as f64/1048576.));}
 if self.tray.conflicts {ui.colored_label(Color32::LIGHT_RED,"A global shortcut is unavailable.");}
 diagnostics(ui,&self.engine.index,self.engine.scanning,accent)
},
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
        // Draft controls are drawn after the panels. Synchronize all surfaces
        // together on the next frame, including undo and section reset.
        if colors != pref.theme.colors(&pref.draft)
            || settings_finish(pref.theme, &pref.draft) != glass
            || accent_for(pref.theme, &pref.draft) != accent
        {
            ctx.request_repaint();
        }
        if pref.error.is_some()
            && ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(
                        e,
                        Event::Text(_)
                            | Event::Key {
                                key: Key::Backspace,
                                ..
                            }
                    )
                })
            })
        {
            pref.error = None;
        }
        if save && let Some(error) = pref.validate_links() {
            pref.error = Some(error);
            pref.tab = 5;
            return;
        }
        if save && !dirty(pref) {
            close = true;
            save = false;
        }
        if save && let Some(mut prefs) = self.prefs.take() {
            prefs
                .draft
                .links
                .retain(|l| l.pinned || !l.alias.is_empty());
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
            let bindings = s.shortcuts != old.shortcuts;
            if bindings && !self.tray.bind(&s.shortcuts) {
                if change_key {
                    self.tray.register(old.shortcut);
                }
                self.tray.bind(&old.shortcuts);
                prefs.error = Some("Global shortcut conflict. Settings were not changed.");
                self.prefs = Some(prefs);
                return;
            }
            if s.save().is_err() {
                if bindings {
                    self.tray.bind(&old.shortcuts);
                }
                if change_key {
                    self.tray.register(old.shortcut);
                }
                prefs.error = Some("Could not write settings.");
                self.prefs = Some(prefs);
                return;
            }
            let rebuild = s.live != old.live
                || s.cache != old.cache
                || s.portable != old.portable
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
                && let Some(p) = windows::index_file(self.engine.settings.portable)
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_glass_tracks_only_selected_layout() {
        let mut s = Settings {
            glass_legacy: true,
            ..Default::default()
        };
        assert!(settings_finish(Theme::Classic, &s).is_none());
        assert!(settings_finish(Theme::Legacy, &s).is_some());
        s.glass_classic = true;
        assert!(settings_finish(Theme::Classic, &s).is_some());
        assert!(settings_finish(Theme::Dev, &s).is_none());
    }
    #[test]
    fn hotkey_encoding_and_reset_are_scoped() {
        assert_eq!(
            recorded(Key::Space, Modifiers::CTRL | Modifiers::ALT),
            Some(0)
        );
        assert_eq!(recorded(Key::A, Modifiers::NONE), None);
        assert_eq!(recorded(Key::F12, Modifiers::ALT), None);
        assert_eq!(
            shortcut_name(recorded(Key::J, Modifiers::CTRL | Modifiers::SHIFT).unwrap()),
            "Ctrl + Shift + J"
        );
        let mut app = Launcher::new(Theme::Dev, crate::tray::Tray::detached());
        app.preferences();
        let p = app.prefs.as_mut().unwrap();
        p.tab = 2;
        p.draft.compact = true;
        p.draft.glass_classic = true;
        p.draft.shortcut = 1;
        p.draft.commands = false;
        p.reset_page();
        assert!(
            !p.draft.glass_classic
                && !p.draft.compact
                && !p.draft.commands
                && p.draft.shortcut == 1
        );
        p.draft.rgb = [0; 3];
        p.draft.accent = 6;
        assert!(accent_for(Theme::Classic, &p.draft).r() >= 130);
    }
}
