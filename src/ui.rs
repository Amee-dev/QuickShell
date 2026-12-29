mod dev;
mod legacy;
mod theme;
use crate::{
    command::{self, Console, Shell},
    engine::Engine,
    history::History,
    icons::Icons,
    search::{Kind, Query, Results},
    windows,
};
use eframe::egui::{self, *};
pub use theme::Theme;

use std::path::PathBuf;

const BG: Color32 = Color32::from_rgb(19, 22, 29);
const PANEL: Color32 = Color32::from_rgb(30, 35, 45);
const EDGE: Color32 = Color32::from_rgb(49, 56, 69);
const LIGHT: Color32 = Color32::from_rgb(236, 240, 249);
const DIM: Color32 = Color32::from_rgb(156, 168, 188);
const MINT: Color32 = Color32::from_rgb(106, 231, 193);
const SELECT: Color32 = Color32::from_rgb(31, 55, 56);
const TABS: [(Option<Kind>, &str); 4] = [
    (None, "All"),
    (Some(Kind::App), "Apps"),
    (Some(Kind::File), "Files"),
    (Some(Kind::Folder), "Folders"),
];

pub struct Launcher {
    icons: Option<Icons>,
    console: Console,
    history: History,
    engine: Engine,
    scope: Option<PathBuf>,
    input: String,
    tab: usize,
    hits: Results,
    selected: usize,
    scroll: bool,
    busy: bool,
    pending_enter: Option<bool>,
    message: Option<&'static str>,
    pub tray: crate::tray::Tray,
    pub theme: Theme,
    requested: Option<Theme>,
}

impl Launcher {
    pub fn new(theme: Theme, tray: crate::tray::Tray) -> Self {
        let mut engine = Engine::new();
        let scope = std::env::args_os()
            .nth(1)
            .filter(|arg| arg != "--background")
            .and_then(|s| std::path::absolute(s).ok())
            .filter(|p| p.is_dir());
        engine.scan(scope.clone());
        Self {
            icons: None,
            console: Console::default(),
            history: History::load(),
            engine,
            scope,
            tray,
            theme,
            requested: None,
            input: String::new(),
            tab: 0,
            hits: Results::default(),
            selected: 0,
            scroll: false,
            busy: false,
            pending_enter: None,
            message: None,
        }
    }

    pub fn attach(&mut self, cc: &eframe::CreationContext<'_>) {
        let ctx = &cc.egui_ctx;
        self.tray.attach(cc);
        let mut style = (*ctx.style()).clone();
        style.visuals = Visuals::dark();
        style.visuals.selection.bg_fill = SELECT;
        style.visuals.text_cursor.stroke.color = MINT;
        style.spacing.item_spacing = vec2(6., 0.);
        style.spacing.button_padding = vec2(9., 5.);
        style.visuals.widgets.inactive.weak_bg_fill = PANEL;
        style.visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
        ctx.set_style(style);
        theme::load_fonts(ctx);
        self.engine.wake.set(Some(ctx.clone()));
        self.icons = Some(Icons::new(ctx.clone()));
        if !self.engine.scanning && self.engine.index.count == 0 {
            self.reload();
        }
        self.scroll = true;
    }

    pub fn detach(&mut self) {
        self.engine.wake.set(None);
        self.icons = None;
        self.pending_enter = None;
    }

    pub fn release_index(&mut self) {
        self.hits = Results::default();
        self.engine.release();
    }

    fn query(&self) -> Query {
        Query::parse(&self.input, TABS[self.tab].0)
    }

    fn dev_command(&self) -> Option<(Shell, &str)> {
        if self.theme == Theme::Dev {
            command::parse(&self.input)
        } else {
            None
        }
    }

    fn run_command(&mut self) {
        if self.console.running() {
            return;
        }
        if let Some((shell, body)) = self.dev_command()
            && !body.trim().is_empty()
        {
            let body = body.to_owned();
            self.console
                .start(self.engine.wake.clone(), shell, body, self.scope.clone());
        }
    }

    fn search(&mut self) {
        let q = if self.dev_command().is_some() {
            Query::parse("", None)
        } else {
            self.query()
        };
        self.busy = !q.text.is_empty();
        self.pending_enter = None;
        self.hits = if self.input.trim().is_empty() {
            self.history.recent(&self.engine.index, q.kind)
        } else {
            Results::default()
        };
        self.engine.submit(q);
        self.selected = 0;
        self.scroll = true;
        self.message = None;
    }

    fn reload(&mut self) {
        self.engine.scan(self.scope.clone());
        self.search();
    }

    fn open(&mut self, ctx: &Context, reveal: bool) {
        let Some(item) = self.hits.get(self.selected) else {
            return;
        };
        match windows::activate(&item.path, reveal) {
            Err(message) => self.message = Some(message),
            Ok(()) => {
                let save_failed =
                    self.history.record(&item, reveal) && self.history.save().is_err();
                self.console.clear();
                self.input.clear();
                self.tab = 0;
                self.search();
                if save_failed {
                    self.message = Some("Could not save recent apps.");
                }
                self.tray.hide(ctx, false);
            }
        }
    }

    fn header(&mut self, ui: &mut Ui) {
        let (rect, drag) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let p = ui.painter();
        let c = rect.left_center();
        let r = rect.right_center();
        p.rect_filled(
            Rect::from_center_size(c + vec2(13., 0.), vec2(26., 24.)),
            6,
            MINT,
        );
        p.line(
            vec![c + vec2(6., -5.), c + vec2(11., 0.), c + vec2(6., 5.)],
            Stroke::new(2_f32, BG),
        );
        p.line_segment(
            [c + vec2(13., 5.), c + vec2(20., 5.)],
            Stroke::new(2_f32, BG),
        );
        p.text(
            c + vec2(36., 0.),
            Align2::LEFT_CENTER,
            "QuickShell",
            FontId::proportional(17.),
            LIGHT,
        );
        self.theme_picker(ui, c + vec2(183., 0.));
        let ix = &self.engine.index;
        let status = self.status();
        let label = p.text(
            r - vec2(111., 0.),
            Align2::RIGHT_CENTER,
            status,
            FontId::proportional(12.),
            DIM,
        );
        p.circle_filled(
            label.left_center() - vec2(10., 0.),
            3.,
            if ix.skipped > 0 { Color32::GOLD } else { MINT },
        );
        for (i, (symbol, tip)) in [
            ("×", "Hide to tray · Ctrl+Q to quit"),
            ("−", "Hide to tray"),
            ("⟳", "Refresh index  F5"),
        ]
        .iter()
        .enumerate()
        {
            let center = r - vec2(12. + 32. * i as f32, 0.);
            let resp = ui
                .interact(
                    Rect::from_center_size(center, Vec2::splat(28.)),
                    Id::new(tip),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(if i == 2 {
                    self.refresh_tip()
                } else {
                    tip.to_string()
                });
            if resp.hovered() {
                p.rect_filled(resp.rect, 5, EDGE);
            }
            p.text(
                center,
                Align2::CENTER_CENTER,
                *symbol,
                FontId::proportional(19.),
                LIGHT,
            );
            if resp.clicked() {
                match i {
                    0 => self.tray.hide(ui.ctx(), true),
                    1 => self.tray.hide(ui.ctx(), false),
                    _ => self.reload(),
                }
            }
        }
    }

    fn search_bar(&mut self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::hover());
        ui.painter().rect(
            rect,
            9,
            PANEL,
            Stroke::new(1_f32, MINT.gamma_multiply(0.75)),
            StrokeKind::Inside,
        );
        let c = rect.left_center() + vec2(23., -2.);
        ui.painter().circle_stroke(c, 7., Stroke::new(2_f32, MINT));
        ui.painter().line_segment(
            [c + vec2(5., 5.), c + vec2(11., 11.)],
            Stroke::new(2_f32, MINT),
        );
        let mut field = rect.shrink2(vec2(45., 8.));
        field.max.x += 30.;
        self.field(ui, field);
    }

    fn field(&mut self, ui: &mut Ui, field: Rect) {
        let (font, color, hint, placeholder) = match self.theme {
            Theme::Classic => (
                FontId::proportional(19.),
                LIGHT,
                DIM,
                "Search apps, files, and folders…",
            ),
            Theme::Legacy => (
                FontId::proportional(21.),
                legacy::INK,
                legacy::SUB,
                "Search apps, files, and folders…",
            ),
            Theme::Dev => (
                dev::mono(18.),
                dev::TEXT,
                dev::MUTED,
                "search, cmd ipconfig, or ps Get-Date",
            ),
        };
        let input = ui.put(
            field,
            TextEdit::singleline(&mut self.input)
                .id(Id::new("search-field"))
                .frame(false)
                .font(font.clone())
                .text_color(color)
                .desired_width(field.width())
                .hint_text(RichText::new(placeholder).font(font).color(hint))
                .vertical_align(Align::Center)
                .interactive(!self.console.running()),
        );
        if !self.console.running() {
            input.request_focus();
        }
        if input.changed() {
            self.console.clear();
            if self.input.is_empty() {
                self.tab = 0;
            }
            self.search();
        }
    }

    fn tabs(&mut self, ui: &mut Ui) {
        ui.add_space(6.);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 40.),
            Layout::left_to_right(Align::Center),
            |ui| {
                for (i, (_, label)) in TABS.iter().enumerate() {
                    let active = i == self.tab;
                    let text =
                        RichText::new(*label)
                            .size(14.)
                            .color(if active { MINT } else { DIM });
                    let btn = Button::new(text)
                        .fill(if active { SELECT } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .min_size(vec2(56., 27.))
                        .corner_radius(6);
                    if ui
                        .add(btn)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.change_tab(i);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let scope = self
                        .scope
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| format!("Local drives  {}", self.engine.drives));
                    if ui
                        .button(RichText::new("Choose folder…").color(LIGHT))
                        .on_hover_text(&scope)
                        .clicked()
                        && let Some(folder) = rfd::FileDialog::new().pick_folder()
                    {
                        self.scope = Some(folder);
                        self.reload();
                    }
                    if self.scope.is_some()
                        && ui
                            .button("Reset")
                            .on_hover_text("Search all local drives")
                            .clicked()
                    {
                        self.scope = None;
                        self.reload();
                    }
                });
            },
        );
    }

    fn change_tab(&mut self, tab: usize) {
        self.tab = tab;
        self.search();
    }

    fn rows(&mut self, ui: &mut Ui) {
        let (light, dim, accent, select, hover) = if self.theme == Theme::Legacy {
            (
                legacy::INK,
                legacy::SUB,
                legacy::ACCENT,
                legacy::ACTIVE,
                legacy::FAINT,
            )
        } else {
            (LIGHT, DIM, MINT, SELECT, PANEL)
        };
        let recent = self.input.trim().is_empty();
        if recent && self.hits.len() == 0 && self.message.is_none() {
            if self.theme == Theme::Legacy {
                self.empty_legacy(ui);
            }
            return;
        }
        let (title, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
        let summary = if recent {
            "RECENTLY OPENED APPS".into()
        } else if self.busy {
            "SEARCHING…".into()
        } else if self.hits.total > self.hits.len() {
            format!("TOP {} OF {} MATCHES", self.hits.len(), self.hits.total)
        } else {
            format!(
                "{} MATCH{}",
                self.hits.total,
                if self.hits.total == 1 { "" } else { "ES" }
            )
        };
        ui.painter().text(
            title.left_center() + vec2(4., 0.),
            Align2::LEFT_CENTER,
            summary,
            FontId::monospace(11.),
            dim,
        );
        if let Some(err) = self.message {
            ui.painter().text(
                title.right_center(),
                Align2::RIGHT_CENTER,
                err,
                FontId::proportional(13.),
                Color32::LIGHT_RED,
            );
        } else if recent {
            let clear = Rect::from_min_size(title.right_top() - vec2(86., 0.), vec2(86., 26.));
            if ui
                .put(
                    clear,
                    Button::new(RichText::new("Clear all").color(dim)).frame(false),
                )
                .clicked()
            {
                self.clear_history();
                return;
            }
        } else if let Some(path) = &self.scope {
            let scope = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            ui.painter().text(
                title.right_center(),
                Align2::RIGHT_CENTER,
                scope.chars().take(40).collect::<String>(),
                FontId::proportional(13.),
                dim,
            );
        }
        let height = ui.available_height();
        if self.hits.len() == 0 {
            if recent {
                return;
            }
            let msg = if self.query().text.is_empty() {
                "Type a name to search."
            } else if self.engine.scanning || self.busy {
                "Searching…"
            } else {
                "No matches. Try a shorter name or another folder."
            };
            ui.centered_and_justified(|ui| ui.label(RichText::new(msg).size(15.).color(dim)));
            return;
        }
        if recent && self.theme == Theme::Legacy {
            self.recent_grid(ui);
            return;
        }
        let mut clicked = None;
        ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, false])
            .show_rows(ui, 54., self.hits.len(), |ui, range| {
                if self.scroll {
                    // The selected row may be outside the virtualized range.
                    let y = ui.next_widget_position().y
                        + (self.selected as f32 - range.start as f32) * 54.;
                    let rect = Rect::from_min_size(pos2(ui.min_rect().left(), y), vec2(1., 54.));
                    ui.scroll_to_rect(rect, None);
                }
                for i in range {
                    let item = self.hits.get(i).expect("visible result");
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::click());
                    let response = response
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(item.path.display().to_string());
                    let selected = i == self.selected;
                    if response.clicked() {
                        clicked = Some(i);
                    }
                    let p = ui.painter();
                    let c = rect.left_center();
                    if selected || response.hovered() {
                        p.rect_filled(
                            rect.shrink2(vec2(0., 1.)),
                            7,
                            if selected { select } else { hover },
                        );
                    }
                    if selected {
                        p.rect_filled(
                            Rect::from_center_size(c + vec2(2., 0.), vec2(3., 24.)),
                            2,
                            accent,
                        );
                    }
                    let center = c + vec2(30., 0.);
                    if ui.is_rect_visible(rect) {
                        if let Some(icon) =
                            self.icons.as_mut().and_then(|icons| icons.get(&item.path))
                        {
                            p.image(
                                icon.id(),
                                Rect::from_center_size(center, Vec2::splat(30.)),
                                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                Color32::WHITE,
                            );
                        } else {
                            draw_icon(p, center, item.kind);
                        }
                    }
                    let mut clip = rect;
                    clip.max.x -= 86.;
                    let text = p.with_clip_rect(clip.intersect(p.clip_rect()));
                    text.text(
                        c + vec2(59., -9.),
                        Align2::LEFT_CENTER,
                        &item.title,
                        FontId::proportional(16.),
                        light,
                    );
                    let detail = if item.kind == Kind::App
                        && item
                            .path
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
                    {
                        "Start Menu".to_owned()
                    } else {
                        let parent = if item.kind == Kind::Folder {
                            item.path.as_path()
                        } else {
                            item.path.parent().unwrap_or(&item.path)
                        }
                        .to_string_lossy();
                        let start = parent.char_indices().rev().nth(70).map(|(i, _)| i);
                        start.map_or_else(|| parent.to_string(), |i| format!("…{}", &parent[i..]))
                    };
                    text.text(
                        c + vec2(59., 10.),
                        Align2::LEFT_CENTER,
                        detail,
                        FontId::proportional(12.),
                        dim,
                    );
                    let action = if selected {
                        "Open"
                    } else {
                        match item.kind {
                            Kind::App => "App",
                            Kind::File => "File",
                            Kind::Folder => "Folder",
                        }
                    };
                    p.text(
                        rect.right_center() - vec2(16., 0.),
                        Align2::RIGHT_CENTER,
                        action,
                        FontId::proportional(13.),
                        if selected { accent } else { dim },
                    );
                }
            });
        self.scroll = false;
        if let Some(i) = clicked {
            self.selected = i;
            self.open(ui.ctx(), ui.input(|i| i.modifiers.ctrl));
        }
    }
}

fn draw_icon(p: &Painter, center: Pos2, kind: Kind) {
    let ink = match kind {
        Kind::App => Color32::from_rgb(175, 171, 255),
        Kind::File => Color32::from_rgb(126, 192, 247),
        Kind::Folder => Color32::from_rgb(251, 199, 119),
    };
    p.rect_filled(
        Rect::from_center_size(center, Vec2::splat(34.)),
        8,
        ink.linear_multiply(0.13),
    );
    let block = |x, y, w, h| Rect::from_center_size(center + vec2(x, y), vec2(w, h));
    let line = Stroke::new(1.5_f32, ink);
    match kind {
        Kind::App => {
            for x in [-4.5, 4.5] {
                for y in [-4.5, 4.5] {
                    p.rect_stroke(block(x, y, 7., 7.), 2, line, StrokeKind::Inside);
                }
            }
        }
        Kind::File => {
            p.rect_stroke(block(0., 0., 14., 18.), 2, line, StrokeKind::Inside);
            for y in [-3., 1., 5.] {
                p.rect_filled(block(0., y, 8., 1.5), 0, ink);
            }
        }
        Kind::Folder => {
            p.rect_filled(block(-5., -6., 9., 4.), 1, ink);
            p.rect_stroke(block(0., 1., 19., 13.), 2, line, StrokeKind::Inside);
        }
    }
}

pub struct View<'a>(pub &'a mut Launcher);
impl eframe::App for View<'_> {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.0.update(ctx);
    }
}
impl Launcher {
    fn update(&mut self, ctx: &Context) {
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Q)) {
            self.tray.quit(ctx);
            return;
        }
        self.console.poll();
        if let Some(icons) = &mut self.icons {
            icons.update(ctx);
        }
        if self.engine.updated() {
            if self.input.trim().is_empty() {
                let recent = self.history.recent(&self.engine.index, TABS[self.tab].0);
                if let Some(old) = self.hits.get(self.selected) {
                    self.selected = recent
                        .items
                        .iter()
                        .position(|r| r.path == old.path)
                        .unwrap_or(0);
                }
                self.hits = recent;
            } else if self.dev_command().is_none() {
                self.engine.submit(self.query());
            }
        }
        if let Some(results) = self.engine.results() {
            // Keep an explicitly selected item steady as more drives come online.
            if self.selected != 0
                && let Some(old) = self.hits.get(self.selected)
            {
                self.selected = results
                    .items
                    .iter()
                    .position(|r| r.path == old.path)
                    .unwrap_or_else(|| self.selected.min(results.len().saturating_sub(1)));
            }
            self.hits = results;
            self.busy = false;
        }
        let key = |k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let reveal = ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Enter));
        let enter = key(Key::Enter) || reveal;
        let intentional_enter = enter
            && !ctx.input(|i| {
                i.raw.events.iter().any(|event| {
                    matches!(
                        event,
                        Event::Key {
                            key: Key::Enter,
                            repeat: true,
                            ..
                        }
                    )
                })
            });

        if !self.console.running() && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::O)) {
            self.location();
        }
        if key(Key::F5) {
            self.reload();
        }
        if key(Key::Escape) {
            if self.console.running() {
                self.console.stop();
            } else if self.input.is_empty() && self.tab == 0 {
                self.tray.hide(ctx, false);
            } else {
                self.console.clear();
                self.input.clear();
                self.tab = 0;
                self.search();
            }
        }
        if key(Key::Tab) && self.dev_command().is_none() {
            self.change_tab((self.tab + 1) % TABS.len());
        }
        let count = self.hits.len().max(1);
        let grid = self.theme == Theme::Legacy && self.input.is_empty();
        if key(Key::ArrowDown) {
            self.selected = if grid && count > 5 {
                if self.selected + 5 < count {
                    self.selected + 5
                } else {
                    self.selected % 5
                }
            } else {
                (self.selected + 1) % count
            };
            self.scroll = true;
        }
        if key(Key::ArrowUp) {
            self.selected = if grid && count > 5 {
                if self.selected >= 5 {
                    self.selected - 5
                } else {
                    (self.selected + 5).min(count - 1)
                }
            } else {
                (self.selected + count - 1) % count
            };
            self.scroll = true;
        }
        if grid {
            if key(Key::ArrowRight) {
                self.selected = (self.selected + 1) % count;
            }
            if key(Key::ArrowLeft) {
                self.selected = (self.selected + count - 1) % count;
            }
        }
        if key(Key::F8) {
            self.switch_theme(ctx, self.theme.next());
        }
        match self.theme {
            Theme::Classic => self.classic_panel(ctx),
            Theme::Legacy => self.legacy_panel(ctx),
            Theme::Dev => self.dev_panel(ctx),
        }
        if let Some(theme) = self.requested.take() {
            self.switch_theme(ctx, theme);
        }
        // Defer quick Enter until the current reply arrives. An edit or Esc cancels it.
        if self.dev_command().is_some() {
            self.pending_enter = None;
            if intentional_enter && !reveal {
                self.run_command();
            }
        } else if intentional_enter {
            self.pending_enter = Some(reveal);
        }
        if self.busy {
            return;
        }
        // Never carry an empty selection forward to a later drive snapshot.
        if let Some(reveal) = self.pending_enter.take() {
            self.open(ctx, reveal);
        }
        let count = self.hits.len().max(usize::from(self.message.is_some()));
        let size = if self.dev_command().is_some() && !self.console.status.is_empty() {
            vec2(754., 458.)
        } else {
            self.theme.size(self.input.trim().is_empty(), count)
        };
        let viewport = ctx.input(|i| (i.viewport().minimized, i.viewport().inner_rect));
        if viewport.0 != Some(true)
            && viewport
                .1
                .is_some_and(|rect| (rect.size() - size).abs().max_elem() > 1.)
        {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        }
    }
}

impl Launcher {
    fn classic_panel(&mut self, ctx: &Context) {
        TopBottomPanel::bottom("keys").frame(egui::Frame::new().fill(PANEL).inner_margin(Margin::symmetric(18,0)))
            .exact_height(39.).show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new("Tab   Filter      Enter   Open      Ctrl + Enter   Reveal      Esc   Clear").size(12.).color(DIM));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(if self.tray.hotkey { "Ctrl + Alt + Space" } else { "Hotkey unavailable" }).size(12.).color(MINT));
                    });
                });
            });
        CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                self.header(ui);
                self.search_bar(ui);
                self.tabs(ui);
                self.rows(ui);
            });
    }
}
