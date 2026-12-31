mod console;
mod dev;
mod extras;
mod help;
mod hub;
mod legacy;
mod palette;
mod theme;
use crate::{
    command::{self, Console, Shell},
    engine::Engine,
    history::History,
    icons::Icons,
    search::{Kind, Query, Results},
    windows,
};
use egui::*;
pub use theme::{GlassFrame, Theme};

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

// Keep the drive visible when the middle of a long Windows path is elided.
fn compact_path(path: &str, limit: usize) -> std::borrow::Cow<'_, str> {
    let prefix = path
        .get(..3)
        .filter(|p| p.ends_with(":\\") || p.ends_with(":/"))
        .unwrap_or("");
    let keep = limit.saturating_sub(prefix.len() + 1);
    let mut tail = path.char_indices().rev();
    let Some((last, ch)) = tail.nth(keep) else {
        return path.into();
    };
    if tail.nth(prefix.len()).is_none() {
        return path.into();
    }
    let start = last + ch.len_utf8();
    format!("{prefix}…{}", &path[start..]).into()
}

fn path_tip(response: Response, item: &crate::search::Item) -> Response {
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_ui(|ui| {
            ui.label(item.path.display().to_string());
        })
}

pub struct Launcher {
    icons: Option<Icons>,
    console: Console,
    history: History,
    engine: Engine,
    scope: Option<PathBuf>,
    input: String,
    highlight_term: String,
    tab: usize,
    hits: Results,
    selected: usize,
    scroll: bool,
    busy: bool,
    pending_enter: Option<bool>,
    copied_until: Option<std::time::Instant>,
    message: Option<&'static str>,
    pub tray: crate::tray::Tray,
    pub theme: Theme,
    pub glass_frame: Option<GlassFrame>,
    requested: Option<Theme>,
    palette: Option<palette::Palette>,
    panel: Option<hub::Panel>,
    intent: Option<hub::Intent>,
    queued: Option<usize>,
    panel_error: Option<&'static str>,
    answer_clicked: bool,
    calc: Vec<(String, String)>,
    file_job: Option<std::sync::mpsc::Receiver<bool>>,
    prefs: Option<extras::Preferences>,
    help: Option<help::Guide>,
    preview: Option<extras::Preview>,
    action: Option<(extras::Action, std::sync::Arc<crate::search::Item>)>,
    answer: Option<crate::tools::Answer>,
    recall: Vec<String>,
    cursor: Option<usize>,
    draft: String,
}

impl Launcher {
    pub fn new(theme: Theme, tray: crate::tray::Tray) -> Self {
        let mut engine = Engine::new();
        engine.settings = crate::settings::Settings::load();
        let scope = std::env::args_os()
            .nth(1)
            .filter(|arg| arg != "--background")
            .and_then(|s| std::path::absolute(s).ok())
            .filter(|p| p.is_dir());
        #[cfg(not(test))]
        engine.scan(scope.clone());
        Self {
            icons: None,
            console: Console::default(),
            history: History::load(),
            engine,
            scope,
            tray,
            theme,
            glass_frame: None,
            requested: None,
            palette: None,
            panel: None,
            intent: None,
            queued: None,
            panel_error: None,
            answer_clicked: false,
            calc: Vec::new(),
            file_job: None,
            prefs: None,
            help: None,
            preview: None,
            action: None,
            answer: None,
            recall: Vec::new(),
            cursor: None,
            draft: String::new(),
            input: String::new(),
            highlight_term: String::new(),
            tab: 0,
            hits: Results::default(),
            selected: 0,
            scroll: false,
            busy: false,
            pending_enter: None,
            copied_until: None,
            message: None,
        }
    }

    pub fn attach(&mut self, ctx: &Context, window: &winit::window::Window) {
        self.tray.attach(window);
        ctx.set_zoom_factor(self.engine.settings.scale as f32 / 100.);
        let mut style = (*ctx.style()).clone();
        style.visuals = Visuals::dark();
        style.visuals.selection.bg_fill = SELECT;
        style.visuals.text_cursor.stroke.color = self.accent();
        style.visuals.text_cursor.blink = false;
        style.spacing.item_spacing = vec2(6., 0.);
        style.spacing.button_padding = vec2(9., 5.);
        style.visuals.widgets.inactive.weak_bg_fill = PANEL;
        style.visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
        ctx.set_style(style);
        theme::load_fonts(ctx);
        self.engine.wake.set(Some(ctx.clone()));
        self.icons = Some(Icons::new(ctx.clone()));
        if !self.engine.scanning && self.engine.index.count == 0 {
            self.engine.scan(self.scope.clone());
            self.search();
        }
        self.scroll = true;
    }

    pub fn detach(&mut self) {
        self.engine.wake.set(None);
        self.icons = None;
        self.pending_enter = None;
    }

    pub fn idle(&self) -> u32 {
        self.engine.settings.idle
    }

    pub fn release_index(&mut self) {
        self.hits = Results::default();
        self.engine.release();
    }

    fn query(&self) -> Query {
        let mut q = Query::parse(&self.input, TABS[self.tab].0);
        q.browse = windows::browse_path(&self.input);
        if self.engine.settings.learn {
            q.ranks = self.history.ranks.clone();
        }
        q
    }

    fn shell_command(&self) -> Option<(Shell, &str)> {
        self.engine
            .settings
            .commands
            .then(|| command::parse(&self.input))
            .flatten()
    }

    fn run_command(&mut self) {
        if self.console.running() {
            return;
        }
        if let Some((shell, body)) = self.shell_command()
            && !body.trim().is_empty()
        {
            let body = body.to_owned();
            if self.engine.settings.recall && self.input.len() <= 8192 {
                self.recall.retain(|c| c != &self.input);
                self.recall.insert(0, self.input.clone());
                self.recall.truncate(30);
                self.cursor = None;
            }
            self.console
                .start(self.engine.wake.clone(), shell, body, self.scope.clone());
        }
    }

    fn copy_result(&mut self, ctx: &Context, text: String) {
        ctx.copy_text(text);
        let delay = std::time::Duration::from_millis(1400);
        self.copied_until = Some(std::time::Instant::now() + delay);
        ctx.request_repaint_after(delay);
    }

    fn search(&mut self) {
        self.copied_until = None;
        self.answer = crate::tools::Answer::parse(&self.input, self.theme == Theme::Dev);
        self.prepare_intent();
        let q = if self.shell_command().is_some() || self.answer.is_some() {
            Query::parse("", None)
        } else {
            self.query()
        };
        self.highlight_term = q
            .browse
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or(&q.text)
            .split(['*', '?', ' '])
            .max_by_key(|s| s.len())
            .unwrap_or_default()
            .to_lowercase();
        if q.browse
            .as_ref()
            .is_some_and(|p| p.as_os_str().as_encoded_bytes().ends_with(b"\\"))
        {
            self.highlight_term.clear();
        }
        let alias = self.alias().filter(|_| !q.text.is_empty());
        self.busy = !q.text.is_empty() && alias.is_none();
        self.pending_enter = None;
        self.hits = if self.input.trim().is_empty() {
            self.home()
        } else if let Some(item) = alias {
            Results::recent(vec![item])
        } else {
            Results::default()
        };
        self.engine.submit(if !self.busy && !q.text.is_empty() {
            Query::parse("", None)
        } else {
            q
        });
        self.selected = 0;
        self.scroll = true;
        self.message = None;
    }

    fn reload(&mut self) {
        self.engine.start(self.scope.clone(), true);
        self.search();
    }

    fn open(&mut self, ctx: &Context, reveal: bool) {
        let Some(item) = self.hits.get(self.selected) else {
            return;
        };
        self.launch(ctx, item, reveal, false);
    }

    fn launch(
        &mut self,
        ctx: &Context,
        item: std::sync::Arc<crate::search::Item>,
        reveal: bool,
        admin: bool,
    ) {
        match windows::launch(&item.path, reveal, admin) {
            Err(message) => self.message = Some(message),
            Ok(()) => {
                let save_failed = self
                    .history
                    .record(&item, reveal, self.engine.settings.learn)
                    && self.history.save().is_err();
                self.console.clear();
                self.input.clear();
                self.tab = 0;
                self.search();
                if save_failed {
                    self.message = Some("Could not save recent apps.");
                }
                if self.engine.settings.hide_on_open {
                    self.tray.hide(ctx, false);
                }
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
            self.icon_ink(),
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
            self.palette_colors().ink(LIGHT),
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
            if ix.skipped > 0 {
                Color32::GOLD
            } else {
                self.accent()
            },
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
            if self.glass_frame.is_some() {
                Color32::from_black_alpha(72)
            } else {
                self.palette_colors().raised(PANEL)
            },
            Stroke::new(1_f32, self.accent().gamma_multiply(0.75)),
            StrokeKind::Inside,
        );
        let c = rect.left_center() + vec2(23., -2.);
        ui.painter()
            .circle_stroke(c, 7., Stroke::new(2_f32, self.icon_ink()));
        ui.painter().line_segment(
            [c + vec2(5., 5.), c + vec2(11., 11.)],
            Stroke::new(2_f32, self.icon_ink()),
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
                if self.engine.settings.commands {
                    "search, cmd ipconfig, or ps Get-Date"
                } else {
                    "search apps, files and folders"
                },
            ),
        };
        let color = self.palette_colors().ink(color);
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
            self.cursor = None;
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
                    let text = RichText::new(*label).size(14.).color(if active {
                        self.accent()
                    } else {
                        DIM
                    });
                    let btn = Button::new(text)
                        .fill(if active {
                            self.highlight(SELECT)
                        } else {
                            Color32::TRANSPARENT
                        })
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
        if self.tab != tab {
            self.tab = tab;
            self.search();
        }
    }

    fn no_matches(&self) -> &'static str {
        if self.tab != 0 {
            "No matches in this filter. Press Tab to switch."
        } else if self.scope.is_some() {
            "No matches here. Ctrl+O returns to your drives."
        } else {
            "No matches. Try a shorter name or press F5 to refresh."
        }
    }
    fn highlight(&self, default: Color32) -> Color32 {
        if let Some(selection) = self.palette_colors().selected() {
            return selection;
        }
        if self.engine.settings.accent == 0 {
            default
        } else {
            self.accent().gamma_multiply(0.17)
        }
    }
    fn paint_title(
        &self,
        p: &Painter,
        at: Pos2,
        title: &str,
        font: FontId,
        color: Color32,
    ) -> Rect {
        let term = &self.highlight_term;
        if !term.is_empty() {
            let lower = title.to_lowercase();
            if let Some(pos) = lower.find(term) {
                let end = pos + term.len();
                if lower.len() == title.len()
                    && title.is_char_boundary(pos)
                    && title.is_char_boundary(end)
                {
                    let mut job = text::LayoutJob::default();
                    for (part, tint) in [
                        (&title[..pos], color),
                        (&title[pos..end], self.accent()),
                        (&title[end..], color),
                    ] {
                        job.append(part, 0., TextFormat::simple(font.clone(), tint));
                    }
                    let galley = p.layout_job(job);
                    let rect = Align2::LEFT_CENTER.anchor_size(at, galley.size());
                    p.galley(rect.min, galley, color);
                    return rect;
                }
            }
        }
        p.text(at, Align2::LEFT_CENTER, title, font, color)
    }
    fn has_pins(&self) -> bool {
        self.engine.settings.links.iter().any(|l| l.pinned)
    }
    fn is_grid(&self) -> bool {
        self.theme == Theme::Legacy && self.input.trim().is_empty() && !self.has_pins()
    }
    fn row_height(&self) -> f32 {
        match (self.theme, self.engine.settings.compact) {
            (Theme::Dev, true) => 24.,
            (Theme::Dev, false) => 31.,
            (_, true) => 42.,
            _ => 54.,
        }
    }
    fn rows(&mut self, ui: &mut Ui) {
        if self.shell_command().is_some() {
            self.command_output(ui);
            return;
        }
        if self.answer.is_some() {
            self.answer_row(ui);
            return;
        }
        let colors = self.palette_colors();
        let (light, dim, accent, select, hover) = if self.theme == Theme::Legacy {
            (
                colors.ink(legacy::INK),
                legacy::SUB,
                self.accent(),
                self.highlight(legacy::ACTIVE),
                legacy::FAINT,
            )
        } else {
            (
                colors.ink(LIGHT),
                DIM,
                self.accent(),
                self.highlight(SELECT),
                colors.raised(PANEL),
            )
        };
        let recent = self.input.trim().is_empty();
        if recent && self.hits.len() == 0 && self.message.is_none() {
            if self.theme == Theme::Legacy {
                self.empty_legacy(ui);
            }
            return;
        }
        let (title, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
        let summary = if self.hits.suggested {
            "DID YOU MEAN?".into()
        } else if recent {
            if self.has_pins() {
                "PINNED & RECENT".into()
            } else {
                "RECENTLY OPENED APPS".into()
            }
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
                    Button::new(RichText::new("Clear recent").color(dim)).frame(false),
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
            let msg = if self.input.trim().trim_matches('"').trim().is_empty() {
                "Type a name to search."
            } else if self.engine.scanning || self.busy {
                "Searching…"
            } else {
                self.no_matches()
            };
            ui.centered_and_justified(|ui| ui.label(RichText::new(msg).size(15.).color(dim)));
            return;
        }
        if self.is_grid() {
            self.recent_grid(ui);
            return;
        }
        let row_h = self.row_height();
        let mut clicked = None;
        ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, false])
            .show_rows(ui, row_h, self.hits.len(), |ui, range| {
                if self.scroll {
                    // The selected row may be outside the virtualized range.
                    let y = ui.next_widget_position().y
                        + (self.selected as f32 - range.start as f32) * row_h;
                    let rect = Rect::from_min_size(pos2(ui.min_rect().left(), y), vec2(1., row_h));
                    ui.scroll_to_rect(rect, None);
                }
                for i in range {
                    let item = self.hits.get(i).expect("visible result");
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    let response = path_tip(response, &item);
                    extras::actions(
                        &response,
                        recent,
                        &self.engine.settings,
                        item.clone(),
                        &mut self.action,
                    );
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
                    self.paint_title(
                        &text,
                        c + vec2(59., -9.),
                        &item.title,
                        FontId::proportional(16.),
                        light,
                    );
                    let detail = if windows::registered(&item.path) {
                        "Windows app".to_owned()
                    } else if item.kind == Kind::App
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
                        compact_path(&parent, 72).into_owned()
                    };
                    text.text(
                        c + vec2(59., 10.),
                        Align2::LEFT_CENTER,
                        detail,
                        FontId::proportional(12.),
                        dim,
                    );
                    let action = if recent
                        && self
                            .engine
                            .settings
                            .links
                            .iter()
                            .any(|l| l.pinned && l.item.path == item.path)
                    {
                        "Pinned"
                    } else if selected {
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

impl Launcher {
    pub fn update(&mut self, ctx: &Context) {
        self.glass_frame = None;
        if let Some(job) = &self.file_job {
            match job.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                result => {
                    self.file_job = None;
                    let ok = result.unwrap_or(false);
                    if ok && !self.engine.settings.live {
                        self.reload();
                    }
                    self.message = Some(if ok {
                        "File operation completed"
                    } else {
                        "File operation cancelled or unavailable"
                    });
                }
            }
        }
        if let Some(id) = crate::tray::take_action().or_else(|| self.queued.take())
            && self.panel.is_none()
            && self.prefs.is_none()
            && self.help.is_none()
            && !self.console.running()
        {
            self.preview = None;
            self.palette = None;
            self.run_entry(ctx, id);
            return;
        }
        if self.panel.is_none()
            && self.help.is_none()
            && self.prefs.is_none()
            && self.preview.is_none()
            && self.palette.is_none()
            && !self.console.running()
            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::J))
        {
            self.windows_panel();
        }
        if self.panel.is_some() {
            self.panel_ui(ctx);
            return;
        }

        if self.capture_hotkey(ctx) {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Q)) {
            self.tray.quit(ctx);
            return;
        }
        self.console.poll();
        if ctx.style().visuals.text_cursor.stroke.color != self.accent() {
            ctx.style_mut(|style| style.visuals.text_cursor.stroke.color = self.accent());
        }
        if let Some(icons) = &mut self.icons {
            icons.update(ctx);
        }
        // Hold the current target while a context menu is open.
        let popup = Popup::is_any_open(ctx);
        let mut suggestion_arrived = false;
        if !popup && self.engine.updated() {
            if self.input.trim().is_empty() {
                let recent = self.home();
                if let Some(old) = self.hits.get(self.selected) {
                    self.selected = recent
                        .items
                        .iter()
                        .position(|r| r.path == old.path)
                        .unwrap_or(0);
                }
                self.hits = recent;
            } else if self.shell_command().is_none()
                && self.answer.is_none()
                && self.alias().is_none()
            {
                self.engine.submit(self.query());
            }
        }
        if !popup && let Some(results) = self.engine.results() {
            // Keep an explicitly selected item steady as more drives come online.
            if self.selected != 0
                && let Some(old) = self.hits.get(self.selected)
            {
                self.selected = results
                    .position(&old.path)
                    .unwrap_or_else(|| self.selected.min(results.len().saturating_sub(1)));
            }
            if results.suggested {
                suggestion_arrived = !self.hits.suggested;
                self.pending_enter = None;
            }
            self.hits = results;
            self.busy = false;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
            Popup::close_all(ctx);
            self.pending_enter = None;
            self.help = if self.help.is_some() {
                None
            } else {
                Some(Default::default())
            };
        }
        if self.help.is_some() {
            self.guide(ctx);
            return;
        }
        if !popup
            && self.preview.is_none()
            && self.prefs.is_none()
            && !self.console.running()
            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::K))
        {
            self.pending_enter = None;
            self.palette = if self.palette.is_some() {
                None
            } else {
                Some(Default::default())
            };
        }
        if self.palette.is_some() {
            self.palette_panel(ctx);
            return;
        }
        if self.preview.is_none()
            && self.prefs.is_none()
            && !self.console.running()
            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Comma))
        {
            self.preferences();
        }
        if self.prefs.is_some() || self.preview.is_some() {
            self.detail_panel(ctx);
            return;
        }
        if !popup && !self.console.running() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowRight))
                && let Some(item) = self.hits.get(self.selected)
                && item.kind == Kind::Folder
            {
                self.browse_folder(ctx, &item.path);
                return;
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowLeft))
                && let Some(path) = windows::browse_path(&self.input)
                && let Some(parent) = path.parent()
            {
                self.browse_folder(ctx, parent);
                return;
            }
        }
        if !popup
            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::P))
            && let Some(item) = self.hits.get(self.selected)
        {
            self.copy_result(ctx, item.path.display().to_string());
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F3))
            && let Some(item) = self.hits.get(self.selected)
        {
            self.preview = Some(extras::Preview::new(item));
            ctx.request_repaint();
            return;
        }
        let key = |k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let reveal = ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Enter));
        let enter = key(Key::Enter) || reveal;
        let intentional_enter = !suggestion_arrived
            && !popup
            && enter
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
        if popup && key(Key::Escape) {
            Popup::close_all(ctx);
            ctx.request_repaint();
        } else if !popup && key(Key::Escape) {
            self.cursor = None;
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
        if !popup && self.shell_command().is_none() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab)) {
                self.change_tab((self.tab + TABS.len() - 1) % TABS.len());
            } else if key(Key::Tab) {
                self.change_tab((self.tab + 1) % TABS.len());
            }
        }
        let count = self.hits.len().max(1);
        if !popup && count > 1 && self.shell_command().is_none() {
            let step = match self.theme {
                Theme::Dev if self.engine.settings.compact => 12,
                Theme::Dev => 9,
                Theme::Legacy if self.is_grid() => 5,
                _ if self.engine.settings.compact => 8,
                _ => 6,
            };
            if key(Key::PageDown) {
                self.selected = (self.selected + step).min(count - 1);
                self.scroll = true;
            }
            if key(Key::PageUp) {
                self.selected = self.selected.saturating_sub(step);
                self.scroll = true;
            }
        }
        let grid = self.is_grid();
        let up = key(Key::ArrowUp);
        let down = key(Key::ArrowDown);
        let history = self.engine.settings.commands
            && self.engine.settings.recall
            && !self.console.running()
            && !self.recall.is_empty()
            && (self.shell_command().is_some()
                || self.cursor.is_some()
                || ["cmd", "ps", "powershell"]
                    .iter()
                    .any(|p| self.input.eq_ignore_ascii_case(p)));
        if history && (up || down) {
            if self.cursor.is_none() {
                self.draft = self.input.clone();
            }
            self.cursor = if up {
                Some(
                    self.cursor
                        .map_or(0, |n| (n + 1).min(self.recall.len() - 1)),
                )
            } else {
                self.cursor.and_then(|n| n.checked_sub(1))
            };
            self.input = self
                .cursor
                .map_or_else(|| self.draft.clone(), |i| self.recall[i].clone());
            self.console.clear();
            self.search();
            let id = Id::new("search-field");
            if let Some(mut state) = TextEdit::load_state(ctx, id) {
                let end = egui::text::CCursor::new(self.input.chars().count());
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(end)));
                state.store(ctx, id);
            }
        }
        if down && !history {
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
        if up && !history {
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
        if self.theme.glass(&self.engine.settings) {
            self.glass_frame = Some(GlassFrame::new(
                self.theme,
                self.accent(),
                &self.engine.settings,
            ));
        }
        match self.theme {
            Theme::Classic => self.classic_panel(ctx),
            Theme::Legacy => self.legacy_panel(ctx),
            Theme::Dev => self.dev_panel(ctx),
        }
        if self.glass_frame.is_some() {
            ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("glass rim")))
                .rect_stroke(
                    ctx.content_rect().shrink(0.5),
                    8,
                    Stroke::new(1_f32, Color32::from_white_alpha(52)),
                    StrokeKind::Inside,
                );
        }
        if let Some(theme) = self.requested.take() {
            self.switch_theme(ctx, theme);
        }
        self.perform(ctx);
        if popup && !Popup::is_any_open(ctx) {
            ctx.request_repaint();
        }
        if self.palette.is_some()
            || self.panel.is_some()
            || self.help.is_some()
            || self.prefs.is_some()
            || self.preview.is_some()
        {
            ctx.request_repaint();
            return;
        }
        // Defer quick Enter until the current reply arrives. An edit or Esc cancels it.
        if self.shell_command().is_some() {
            self.pending_enter = None;
            if intentional_enter && !reveal {
                self.run_command();
            }
        } else if let Some(a) = &self.answer {
            self.pending_enter = None;
            if (intentional_enter || std::mem::take(&mut self.answer_clicked)) && !reveal && a.valid
            {
                self.answer_clicked = false;
                self.respond(ctx);
            }
        } else if intentional_enter && !Popup::is_any_open(ctx) {
            self.pending_enter = Some(reveal);
        }
        if self.busy {
            return;
        }
        // Never carry an empty selection forward to a later drive snapshot.
        if let Some(reveal) = self.pending_enter.take() {
            self.open(ctx, reveal);
        }
        let count = self
            .hits
            .len()
            .max(usize::from(self.message.is_some() || self.answer.is_some()));
        let size = if self.shell_command().is_some() && !self.console.status.is_empty() {
            vec2(self.theme.size(false, 1).x, 458.)
        } else {
            let home = self.input.trim().is_empty() && !self.has_pins();
            let mut size = self.theme.size(home, count);
            if self.engine.settings.compact
                && !self.is_grid()
                && !(home && count == 0 && self.theme == Theme::Classic)
            {
                let (base, min, max) = match self.theme {
                    Theme::Dev => (174., 3, 12),
                    Theme::Classic => (216., 1, 8),
                    Theme::Legacy => (134., 3, 8),
                };
                size.y = base + self.row_height() * count.clamp(min, max) as f32;
            }
            size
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
        TopBottomPanel::bottom("keys")
            .frame(
                egui::Frame::new()
                    .fill(if self.glass_frame.is_some() {
                        Color32::from_black_alpha(47)
                    } else {
                        self.palette_colors().raised(PANEL)
                    })
                    .inner_margin(Margin::symmetric(18, 0)),
            )
            .exact_height(39.)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(if self.shell_command().is_some() {
                            "Enter   Run      Esc   Stop or clear      F1   Help"
                        } else {
                            "Tab   Filter    Enter   Open    Ctrl + Enter   Reveal    F1   Help"
                        })
                        .size(12.)
                        .color(DIM),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(if self.tray.hotkey {
                                extras::shortcut_name(self.engine.settings.shortcut)
                            } else {
                                "Hotkey unavailable".to_owned()
                            })
                            .size(12.)
                            .color(self.accent()),
                        );
                    });
                });
            });
        CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(if self.glass_frame.is_some() {
                        Color32::TRANSPARENT
                    } else {
                        self.palette_colors().bg(BG)
                    })
                    .inner_margin(Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                self.header(ui);
                self.search_bar(ui);
                if self.shell_command().is_none() {
                    self.tabs(ui);
                }
                self.rows(ui);
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_aliases_and_compact_layout_across_themes() {
        let mut app = Launcher::new(Theme::Classic, crate::tray::Tray::detached());
        app.engine.settings = Default::default();
        app.history = Default::default();
        let item = std::sync::Arc::new(crate::search::Item {
            kind: Kind::Folder,
            title: "Games".into(),
            path: r"D:\Games".into(),
        });
        app.engine.settings.links.push(crate::settings::Link {
            item: item.clone(),
            alias: "gm".into(),
            pinned: true,
        });
        let ctx = Context::default();
        theme::load_fonts(&ctx);
        for theme in [Theme::Classic, Theme::Dev, Theme::Legacy] {
            app.theme = theme;
            app.engine.settings.compact = true;
            app.input.clear();
            app.search();
            assert_eq!(app.hits.get(0).unwrap(), item);
            assert!(!app.is_grid());
            assert!(app.row_height() < if theme == Theme::Dev { 31. } else { 54. });
            app.input = "GM".into();
            app.search();
            assert!(!app.busy);
            assert_eq!(app.hits.get(0).unwrap(), item);
            let _ = ctx.run(RawInput::default(), |ctx| app.update(ctx));
            app.change_tab(1);
            assert!(app.alias().is_none());
            app.change_tab(0);
        }
    }

    #[test]
    fn path_shortening_keeps_drive_and_unicode_suffix() {
        let path = "D:\\workspace\\projects\\\u{65e5}\u{672c}\u{8a9e}";
        let label = compact_path(path, 12);
        assert!(label.starts_with("D:\\…") && label.ends_with("\u{65e5}\u{672c}\u{8a9e}"));
        assert_eq!(label.chars().count(), 12);
        assert_eq!(compact_path(r"C:\Tests", 8), r"C:\Tests");
    }

    #[test]
    fn settings_help_and_reverse_filter_preserve_search() {
        let ctx = Context::default();
        theme::load_fonts(&ctx);
        let mut app = Launcher::new(Theme::Dev, crate::tray::Tray::detached());
        app.input = "*.pdf".into();
        let original = app.engine.settings.clone();
        let mut frame = |key, modifiers| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(710., 472.))),
                modifiers,
                events: vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| app.update(ctx));
            (app.prefs.is_some(), app.help.is_some(), app.tab)
        };
        assert_eq!(frame(Key::Comma, Modifiers::CTRL), (true, false, 0));
        for _ in 0..7 {
            assert_eq!(frame(Key::ArrowRight, Modifiers::NONE), (true, false, 0));
        }
        assert_eq!(frame(Key::F1, Modifiers::NONE), (true, true, 0));
        assert_eq!(frame(Key::Escape, Modifiers::NONE), (true, false, 0));
        assert_eq!(frame(Key::Escape, Modifiers::NONE), (false, false, 0));
        assert_eq!(frame(Key::Tab, Modifiers::SHIFT), (false, false, 3));
        assert_eq!(frame(Key::Tab, Modifiers::NONE), (false, false, 0));
        assert_eq!(app.input, "*.pdf");
        assert_eq!(app.engine.settings, original);
    }

    #[test]
    fn shared_shell_and_help_render_in_every_theme_without_executing() {
        let ctx = Context::default();
        theme::load_fonts(&ctx);
        let mut app = Launcher::new(Theme::Classic, crate::tray::Tray::detached());
        app.engine.settings = Default::default();
        let frame = |app: &mut Launcher| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(710., 472.))),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| app.update(ctx));
            assert!(!output.shapes.is_empty());
            assert!(!app.console.running());
        };
        for theme in [Theme::Classic, Theme::Legacy, Theme::Dev] {
            app.theme = theme;
            for (line, shell) in [
                ("cmd echo ok", Shell::Cmd),
                ("ps Get-Date", Shell::PowerShell),
            ] {
                app.input = line.into();
                app.search();
                assert_eq!(app.shell_command().unwrap().0, shell);
                assert!(!app.busy);
                frame(&mut app);
                app.console.status = "Exit 0".into();
                app.console.text = "sample output".into();
                frame(&mut app);
                app.console.clear();
            }
            app.help = Some(Default::default());
            frame(&mut app);
            app.help = None;
        }
        app.engine.settings.commands = false;
        app.search();
        assert!(app.shell_command().is_none() && app.busy);
        assert!(app.recall.is_empty());
    }

    #[test]
    fn command_run_and_recall_do_not_depend_on_theme() {
        let mut app = Launcher::new(Theme::Classic, crate::tray::Tray::detached());
        app.engine.settings = Default::default();
        for theme in [Theme::Classic, Theme::Legacy, Theme::Dev] {
            app.theme = theme;
            app.input = format!("cmd echo {}", theme.name());
            app.search();
            app.run_command();
            let start = std::time::Instant::now();
            while app.console.running() {
                assert!(start.elapsed().as_secs() < 10);
                std::thread::sleep(std::time::Duration::from_millis(15));
                app.console.poll();
            }
            assert_eq!(app.console.text.trim(), theme.name());
            assert_eq!(app.recall[0], app.input);
        }
        assert_eq!(app.recall.len(), 3);
        app.engine.settings.commands = false;
        app.run_command();
        assert!(!app.console.running());
    }
}
