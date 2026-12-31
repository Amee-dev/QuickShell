//! Tools are created on demand and dropped when dismissed. Only saved entries
//! and the bounded, in-memory calculator history survive closing a panel.
use super::*;
use crate::{
    settings::{ACTIONS, Settings, Shortcut, TYPES},
    windows::desktop::{self, Op},
};
use std::path::Path;
pub(super) enum Intent {
    Entry(usize),
    Web(String),
}
pub(super) enum Panel {
    Windows(Vec<desktop::Window>, String, usize),
    Library,
    Edit(Option<usize>, Shortcut, bool),
    History,
    Power,
    Confirm(usize),
    File(Op, PathBuf, String),
    Import(Box<Settings>, Theme),
    Notice(String),
}
fn web(input: &str) -> Option<(&'static str, String)> {
    let (site, term) = input.trim().split_once(' ')?;
    let (label, base) = match site {
        "gh" => ("SEARCH GITHUB", "https://github.com/search?q="),
        "yt" => (
            "SEARCH YOUTUBE",
            "https://www.youtube.com/results?search_query=",
        ),
        "g" => ("SEARCH GOOGLE", "https://www.google.com/search?q="),
        _ => return None,
    };
    let mut url = base.to_string();
    for b in term.trim().bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            url.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(url, "%{b:02X}");
        }
    }
    Some((label, url))
}
fn draft(mode: usize, spec: String) -> Panel {
    Panel::Edit(
        None,
        Shortcut {
            mode,
            spec,
            ..Default::default()
        },
        false,
    )
}
fn settings_file(s: &Settings, theme: Theme) -> String {
    format!("QuickShell profile 1\t{}\n{}", theme.name(), s.encode())
}
fn decode_profile(text: &str) -> Option<(Settings, Theme)> {
    let (layout, body) = text
        .strip_prefix("QuickShell profile 1\t")?
        .split_once('\n')?;
    let theme = Theme::parse(layout);
    if layout != theme.name() || !body.starts_with("qs5=") || !Settings::valid(body) {
        return None;
    }
    let s = Settings::parse(body);
    if s.encode() != body {
        return None;
    }
    Some((s, theme))
}
impl Launcher {
    pub fn follow_pointer(&self) -> bool {
        self.engine.settings.pointer
    }
    pub(super) fn prepare_intent(&mut self) {
        self.intent = None;
        self.answer_clicked = false;
        if self.input.trim().is_empty() || self.shell_command().is_some() {
            return;
        }
        if let Some((i, e)) = self
            .engine
            .settings
            .shortcuts
            .iter()
            .enumerate()
            .find(|(_, e)| e.name.eq_ignore_ascii_case(self.input.trim()))
        {
            self.intent = Some(Intent::Entry(i));
            let summary = if e.mode == 1 {
                format!("{}  ·  {} targets", e.name, e.spec.lines().count())
            } else {
                e.spec.clone()
            };
            self.answer = Some(crate::tools::Answer::new(TYPES[e.mode], Some(summary)));
        } else if let Some((label, url)) = web(&self.input) {
            self.intent = Some(Intent::Web(url));
            self.answer = Some(crate::tools::Answer::new(
                label,
                Some(
                    self.input
                        .trim()
                        .split_once(' ')
                        .unwrap()
                        .1
                        .trim()
                        .to_owned(),
                ),
            ));
        }
    }
    pub(super) fn respond(&mut self, ctx: &Context) {
        match &self.intent {
            Some(Intent::Entry(i)) => self.run_entry(ctx, *i),
            Some(Intent::Web(url)) => {
                let ok = desktop::url(url);
                self.finish_launch(ctx, ok);
            }
            None => {
                if let Some(a) = &self.answer
                    && a.valid
                {
                    let v = a.value.clone();
                    self.calc.retain(|(expr, _)| expr != &self.input);
                    if self.input.len() <= 512 {
                        self.calc.insert(0, (self.input.clone(), v.clone()));
                        self.calc.truncate(20);
                    }
                    self.copy_result(ctx, v);
                }
            }
        }
    }
    fn finish_launch(&mut self, ctx: &Context, ok: bool) {
        if !ok {
            self.panel = Some(Panel::Notice(
                "One or more targets could not be opened. Check paths and aliases.".into(),
            ));
            return;
        }
        self.input.clear();
        self.tab = 0;
        self.search();
        if self.engine.settings.hide_on_open {
            self.tray.hide(ctx, false);
        }
    }
    pub(super) fn run_entry(&mut self, ctx: &Context, i: usize) {
        let Some(e) = self.engine.settings.shortcuts.get(i).cloned() else {
            return;
        };
        if !e.valid() {
            return;
        }
        self.pending_enter = None;
        match e.mode {
            0 => {
                self.input = e.spec;
                self.tab = 0;
                self.search();
            }
            1 => {
                let mut ok = true;
                for line in e.spec.lines().map(str::trim) {
                    ok &= if line.starts_with("https://") {
                        desktop::url(line)
                    } else if let Some(link) = self
                        .engine
                        .settings
                        .links
                        .iter()
                        .find(|l| l.alias.eq_ignore_ascii_case(line))
                    {
                        windows::launch(&link.item.path, false, false).is_ok()
                    } else if Path::new(line).is_absolute() || windows::registered(Path::new(line))
                    {
                        windows::launch(Path::new(line), false, false).is_ok()
                    } else {
                        false
                    };
                }
                self.finish_launch(ctx, ok);
            }
            2 => match e.spec.as_str() {
                "Windows" => self.windows_panel(),
                "Settings" => self.preferences(),
                "Diagnostics" => {
                    self.preferences();
                    self.prefs.as_mut().unwrap().tab = 6;
                }
                "Calculator history" => self.panel = Some(Panel::History),
                "Quick actions" => self.palette = Some(Default::default()),
                _ => self.reload(),
            },
            _ => {
                if let Some(link) = self
                    .engine
                    .settings
                    .links
                    .iter()
                    .find(|l| l.alias.eq_ignore_ascii_case(&e.spec))
                {
                    self.launch(ctx, link.item.clone(), false, false);
                } else {
                    self.panel = Some(Panel::Notice(
                        "Alias unavailable. Edit the shortcut or restore its alias.".into(),
                    ));
                }
            }
        }
        ctx.request_repaint();
    }
    pub(super) fn windows_panel(&mut self) {
        self.panel = Some(Panel::Windows(desktop::windows(), String::new(), 0));
    }
    pub(super) fn new_entry(&mut self, mode: usize) {
        self.panel = Some(draft(
            mode,
            match mode {
                0 => self.input.clone(),
                1 => self
                    .hits
                    .get(self.selected)
                    .map(|i| i.path.display().to_string())
                    .unwrap_or_default(),
                _ => ACTIONS[0].into(),
            },
        ));
    }
    pub(super) fn start_file(&mut self, op: Op, path: PathBuf) {
        if self.file_job.is_some() {
            self.panel = Some(Panel::Notice("A file operation is still running.".into()));
            return;
        }
        let target = match op {
            Op::Rename => path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            Op::Recycle => String::new(),
            _ => {
                let Some(folder) = rfd::FileDialog::new().pick_folder() else {
                    return;
                };
                folder.display().to_string()
            }
        };
        self.panel = Some(Panel::File(op, path, target));
    }
    pub(super) fn export(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name("QuickShell.qsp")
            .add_filter("QuickShell profile", &["qsp"])
            .save_file()
        {
            let saved = path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("qsp"))
                && std::fs::write(path, settings_file(&self.engine.settings, self.theme)).is_ok();
            self.panel = Some(Panel::Notice(
                if saved {
                    "Profile exported. Keep it private. It contains paths and workspace URLs."
                } else {
                    "Could not save the .qsp profile."
                }
                .into(),
            ));
        }
    }
    pub(super) fn import(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("QuickShell profile", &["qsp"])
            .pick_file()
        {
            let parsed = path
                .metadata()
                .ok()
                .filter(|m| m.len() <= 1024 * 1024)
                .and_then(|_| std::fs::read_to_string(path).ok())
                .and_then(|s| decode_profile(&s));
            self.panel = Some(match parsed {
                Some((s, t)) => Panel::Import(Box::new(s), t),
                None => Panel::Notice(
                    "Invalid or unsupported QuickShell profile. Nothing changed.".into(),
                ),
            });
        }
    }
    fn save_entries(&mut self, entries: Vec<Shortcut>) -> Result<(), &'static str> {
        let old = &self.engine.settings;
        if entries.len() > 32 {
            return Err("Limit reached. Remove an entry first.");
        }
        if entries.iter().enumerate().any(|(i, e)| {
            !e.valid()
                || entries[..i]
                    .iter()
                    .any(|o| o.name.eq_ignore_ascii_case(&e.name))
                || old
                    .links
                    .iter()
                    .any(|l| l.alias.eq_ignore_ascii_case(&e.name))
        }) {
            return Err(
                "Check the name and targets. Names must be unique and start with a letter.",
            );
        }
        if !self.tray.bind(&entries) {
            self.tray.bind(&old.shortcuts);
            return Err("Shortcut unavailable. Choose a different combination.");
        }
        let mut s = old.clone();
        s.shortcuts = entries;
        if s.save().is_err() {
            self.tray.bind(&old.shortcuts);
            return Err("Cannot save preferences.");
        }
        self.engine.settings = s;
        self.search();
        Ok(())
    }
    pub(super) fn panel_ui(&mut self, ctx: &Context) {
        let Some(mut page) = self.panel.take() else {
            return;
        };
        self.pending_enter = None;
        let accent = self.accent();
        let mut next = None;
        let mut close = false;
        let mut recorded_now = false;
        if let Panel::Edit(_, e, recording) = &mut page
            && *recording
            && let Some((key, m)) = ctx.input(|i| {
                i.events.iter().find_map(|v| {
                    if let Event::Key {
                        key,
                        modifiers,
                        pressed: true,
                        repeat: false,
                        ..
                    } = v
                    {
                        Some((*key, *modifiers))
                    } else {
                        None
                    }
                })
            })
        {
            recorded_now = true;
            if key == Key::Escape {
                *recording = false;
            } else if let Some(code) = extras::recorded(key, m) {
                e.key = Some(code);
                *recording = false;
            }
        }
        let key = |k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if !recorded_now && key(Key::Escape) {
            self.panel_error = None;
            ctx.request_repaint();
            return;
        }
        let size = vec2(650., 452.);
        if (ctx.content_rect().size() - size).length() > 1. {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        }
        let title = match &page {
            Panel::Windows(..) => "Switch window",
            Panel::Library => "Saved shortcuts",
            Panel::Edit(..) => "Shortcut editor",
            Panel::History => "Calculator history",
            Panel::Power => "System controls",
            Panel::Confirm(i) => desktop::POWER[*i],
            Panel::File(op, ..) => op.title(),
            Panel::Import(..) => "Review profile",
            Panel::Notice(_) => "QuickShell",
        };
        CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(20))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(8., 8.);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).size(21.).strong().color(accent));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui.button("Back   Esc").clicked();
                    });
                });
                ui.separator();
                if let Some(error) = self.panel_error {
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
                let action = ScrollArea::vertical()
                    .id_salt(title)
                    .show(ui, |ui| self.panel_body(ctx, ui, &mut page, recorded_now))
                    .inner;
                close |= action.0;
                next = action.1;
            });
        if close || next.is_some() {
            self.panel_error = None;
            self.panel = next;
            ctx.request_repaint();
        } else {
            self.panel = Some(page);
        }
    }
    fn panel_body(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        page: &mut Panel,
        recorded_now: bool,
    ) -> (bool, Option<Panel>) {
        let key = |k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let mut close = false;
        let mut next = None;
        let accent = self.accent();
        ui.set_min_width(ui.available_width());
        match page {
            Panel::Windows(windows, filter, row) => {
                let down = key(Key::ArrowDown);
                let up = key(Key::ArrowUp);
                let enter = key(Key::Enter);
                let field = ui.add(
                    TextEdit::singleline(filter)
                        .desired_width(f32::INFINITY)
                        .hint_text("Filter open windows…")
                        .margin(Margin::same(8)),
                );
                field.request_focus();
                if field.changed() {
                    *row = 0;
                }
                let text = filter.to_lowercase();
                let rows: Vec<_> = windows
                    .iter()
                    .filter(|w| w.title.to_lowercase().contains(&text))
                    .collect();
                if rows.is_empty() {
                    ui.label("No matching windows.");
                    return (false, None);
                }
                *row = (*row).min(rows.len() - 1);
                if down {
                    *row = (*row + 1) % rows.len();
                }
                if up {
                    *row = (*row + rows.len() - 1) % rows.len();
                }

                for (i, w) in rows.iter().enumerate() {
                    let r = ui.add_sized(
                        [ui.available_width(), 30.],
                        Button::new(&w.title).truncate().selected(*row == i),
                    );
                    if *row == i && (up || down || field.changed()) {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() || enter && *row == i {
                        if w.activate() {
                            close = true;
                            self.tray.hide(ctx, false);
                        } else {
                            self.panel_error =
                                Some("Unable to switch. The window may have closed.");
                        }
                    }
                }
            }
            Panel::Library => {
                ui.horizontal_wrapped(|ui| {
                    for (k, t) in TYPES.iter().enumerate() {
                        if ui.button(format!("+ {t}")).clicked() {
                            next = Some(draft(
                                k,
                                if k == 2 {
                                    ACTIONS[0].into()
                                } else {
                                    String::new()
                                },
                            ));
                        }
                    }
                });
                ui.label("Enter a saved name in the launcher, or assign a global shortcut.");
                if self.tray.conflicts {
                    ui.colored_label(
                        Color32::LIGHT_RED,
                        "One or more global shortcuts are unavailable.",
                    );
                }
                for (i, e) in self.engine.settings.shortcuts.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170., 28.],
                            Label::new(RichText::new(&e.name).strong()).truncate(),
                        );
                        ui.colored_label(accent, TYPES[e.mode]);
                        if let Some(k) = e.key {
                            ui.monospace(extras::shortcut_name(k));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Edit").clicked() {
                                next = Some(Panel::Edit(Some(i), e.clone(), false));
                            }
                            if ui.button("Run").clicked() {
                                close = true;
                                self.queued = Some(i);
                            }
                        });
                    });
                    ui.separator();
                }
            }
            Panel::Edit(index, e, recording) => {
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.add(
                        TextEdit::singleline(&mut e.name)
                            .char_limit(32)
                            .hint_text("work"),
                    );
                    for (i, t) in TYPES.iter().enumerate() {
                        if ui.selectable_label(e.mode == i, *t).clicked() && e.mode != i {
                            e.mode = i;
                            e.spec = if i == 2 {
                                ACTIONS[0].into()
                            } else {
                                String::new()
                            };
                        }
                    }
                });
                match e.mode {
                    0 => {
                        ui.label("Search query  ·  saved searches never run shell commands");
                        ui.add(
                            TextEdit::singleline(&mut e.spec)
                                .desired_width(f32::INFINITY)
                                .hint_text("type:docs modified:week"),
                        );
                    }
                    1 => {
                        ui.label("One target per line  ·  local paths, aliases or HTTPS links  ·  up to 16");
                        ui.add(
                            TextEdit::multiline(&mut e.spec)
                                .desired_rows(4)
                                .desired_width(f32::INFINITY)
                                .hint_text("editor\nC:\\Projects\nhttps://github.com"),
                        );
                        ui.horizontal(|ui| {
                            let p = if ui.button("Add file…").clicked() {
                                rfd::FileDialog::new().pick_file()
                            } else if ui.button("Add folder…").clicked() {
                                rfd::FileDialog::new().pick_folder()
                            } else {
                                None
                            };
                            if let Some(p) = p {
                                if !e.spec.is_empty() && !e.spec.ends_with('\n') {
                                    e.spec.push('\n');
                                }
                                e.spec.push_str(&p.display().to_string());
                            }
                        });
                    }
                    2 => {
                        ui.horizontal_wrapped(|ui| {
                            for a in ACTIONS {
                                ui.selectable_value(&mut e.spec, a.into(), a);
                            }
                        });
                    }
                    _ => {
                        ui.label("Select an existing alias from Settings → Pins & aliases.");
                        ui.horizontal_wrapped(|ui| {
                            for l in &self.engine.settings.links {
                                if !l.alias.is_empty() {
                                    ui.selectable_value(&mut e.spec, l.alias.clone(), &l.alias);
                                }
                            }
                        });
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Global shortcut");
                    if ui
                        .button(if *recording {
                            "Press Ctrl or Alt + key…".into()
                        } else {
                            e.key
                                .map(extras::shortcut_name)
                                .unwrap_or_else(|| "Record…".into())
                        })
                        .clicked()
                    {
                        *recording = !*recording;
                    }
                    if ui.small_button("Clear key").clicked() {
                        *recording = false;
                        e.key = None;
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Save shortcut").clicked()
                        || (!recorded_now
                            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::S)))
                    {
                        let mut all = self.engine.settings.shortcuts.clone();
                        if let Some(i) = *index {
                            all[i] = e.clone();
                        } else {
                            all.push(e.clone());
                        }
                        match self.save_entries(all) {
                            Ok(()) => next = Some(Panel::Library),
                            Err(err) => self.panel_error = Some(err),
                        }
                    }
                    if let Some(i) = *index
                        && ui.button("Remove shortcut").clicked()
                    {
                        let mut all = self.engine.settings.shortcuts.clone();
                        all.remove(i);
                        match self.save_entries(all) {
                            Ok(()) => next = Some(Panel::Library),
                            Err(err) => self.panel_error = Some(err),
                        }
                    }
                });
            }
            Panel::History => {
                ui.label(
                    "The last 20 copied calculations and conversions stay in memory until exit.",
                );
                if ui.button("Clear history").clicked() {
                    self.calc.clear();
                }
                for (expr, value) in &self.calc {
                    if ui.button(format!("{expr}   →   {value}")).clicked() {
                        ctx.copy_text(value.clone());
                        close = true;
                    }
                }
            }
            Panel::Power => {
                ui.label("Select an action. Power changes require a second click.");
                for (i, t) in desktop::POWER.iter().enumerate() {
                    if ui
                        .add_sized([ui.available_width(), 36.], Button::new(*t))
                        .clicked()
                    {
                        if i == 0 {
                            if desktop::power(i) {
                                close = true;
                                self.tray.hide(ctx, false);
                            } else {
                                self.panel_error = Some("Unable to open Settings.");
                            }
                        } else {
                            next = Some(Panel::Confirm(i));
                        }
                    }
                }
            }
            Panel::Confirm(i) => {
                ui.label("Save your work before continuing. This action affects the entire PC.");
                if ui
                    .button(format!("Confirm · {}", desktop::POWER[*i]))
                    .clicked()
                {
                    if desktop::power(*i) {
                        close = true;
                        self.tray.hide(ctx, false);
                    } else {
                        self.panel_error = Some("Windows declined this action.");
                    }
                }
            }
            Panel::File(op, path, target) => {
                ui.label("Selected item");
                ui.monospace(path.display().to_string());
                match op {
                    Op::Rename => {
                        ui.label("New name");
                        ui.add(TextEdit::singleline(target).desired_width(f32::INFINITY));
                    }
                    Op::Recycle => {
                        ui.label("Check the selected item before continuing. Folders include their contents.");
                    }
                    _ => {
                        ui.label("Destination");
                        ui.monospace(&*target);
                    }
                }
                if ui.button(format!("Confirm · {}", op.title())).clicked() {
                    let (send, recv) = std::sync::mpsc::channel();
                    let wake = ctx.clone();
                    let (o, p, t) = (*op, path.clone(), target.clone());
                    std::thread::spawn(move || {
                        let _ = send.send(desktop::file_op(o, &p, Path::new(&t)));
                        wake.request_repaint();
                    });
                    self.file_job = Some(recv);
                    close = true;
                }
            }
            Panel::Import(s, t) => {
                ui.label("Only import trusted profiles. Review paths and global shortcuts. Settings will open for a final review before saving.");
                ui.label(format!(
                    "{} · {} links · {} shortcuts · commands {}",
                    t.name(),
                    s.links.len(),
                    s.shortcuts.len(),
                    if s.commands { "on" } else { "off" }
                ));
                for e in &s.shortcuts {
                    ui.monospace(format!(
                        "{}  {}  {}\n{}",
                        e.name,
                        TYPES[e.mode],
                        e.key.map(extras::shortcut_name).unwrap_or_default(),
                        e.spec
                    ));
                }
                for l in &s.links {
                    ui.monospace(format!("{}  {}", l.alias, l.item.path.display()));
                }
                if ui.button("Review in Settings").clicked() {
                    self.preferences();
                    let p = self.prefs.as_mut().unwrap();
                    p.draft = *s.clone();
                    p.theme = *t;
                    close = true;
                }
            }
            Panel::Notice(text) => {
                ui.label(&*text);
            }
        }
        (close, next)
    }
}
#[test]
fn panels_preserve_launcher_and_do_not_run_actions_on_render() {
    let mut app = Launcher::new(Theme::Dev, crate::tray::Tray::detached());
    app.engine.settings = Settings::default();
    app.input = "*.pdf".into();
    let ctx = Context::default();
    theme::load_fonts(&ctx);
    for page in [
        Panel::Library,
        draft(0, "*.pdf".into()),
        draft(1, String::new()),
        draft(2, ACTIONS[0].into()),
        draft(3, String::new()),
        Panel::Power,
        Panel::Confirm(4),
        Panel::History,
        Panel::Windows(Vec::new(), String::new(), 0),
        Panel::Import(Box::default(), Theme::Classic),
        Panel::File(Op::Recycle, "fixture".into(), String::new()),
    ] {
        app.panel = Some(page);
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(650., 452.))),
                ..Default::default()
            },
            |ctx| app.update(ctx),
        );
        assert!(app.panel.is_some() && app.file_job.is_none());
        assert_eq!(app.input, "*.pdf");
    }
}
#[test]
fn named_search_web_and_calculator_dispatch() {
    let ctx = Context::default();
    let mut app = Launcher::new(Theme::Classic, crate::tray::Tray::detached());
    app.engine.settings = Settings::default();
    let mut s = Shortcut {
        name: "weekly".into(),
        mode: 0,
        spec: "type:docs modified:7d".into(),
        key: None,
    };
    app.engine.settings.shortcuts.push(s.clone());
    app.input = "WEEKLY".into();
    app.search();
    assert!(matches!(app.intent, Some(Intent::Entry(0))));
    app.respond(&ctx);
    assert_eq!(app.input, s.spec);
    s.spec = "cmd echo test".into();
    assert!(!s.valid());
    s.mode = 1;
    assert!(!s.valid());
    s.spec = "javascript:alert(1)".into();
    assert!(!s.valid());
    s.spec = "editor\nC:\\Projects\nhttps://example.com".into();
    assert!(s.valid());
    app.input = "yt rust".into();
    app.search();
    assert!(matches!(app.intent, Some(Intent::Web(_))));
    for n in 1..=22 {
        app.input = format!("={n}+1");
        app.search();
        app.respond(&ctx);
    }
    assert_eq!(app.calc.len(), 20);
    assert_eq!(app.calc[0].1, "23");
}
#[test]
fn web_encoding_and_profile_round_trip() {
    assert_eq!(
        web("gh rust & c++").unwrap().1,
        "https://github.com/search?q=rust%20%26%20c%2B%2B"
    );
    assert!(web("github test").is_none());
    let mut s = Settings::default();
    s.shortcuts.push(Shortcut {
        name: "work".into(),
        mode: 1,
        key: Some(0x34a),
        spec: "C:\\Projects\nhttps://github.com".into(),
    });
    assert!(s.shortcuts[0].valid());
    let data = settings_file(&s, Theme::Classic);
    assert_eq!(decode_profile(&data).unwrap().0, s);
    assert!(decode_profile(&data.replace("Projects", "Other")).is_none());
}
