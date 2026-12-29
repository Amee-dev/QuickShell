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
        Self { item, text, info }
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
impl Launcher {
    pub(super) fn accent(&self) -> Color32 {
        match self.engine.settings.accent {
            0 => match self.theme {
                Theme::Classic => MINT,
                Theme::Dev => dev::GREEN,
                Theme::Legacy => legacy::ACCENT,
            },
            n => COLORS[n],
        }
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
        });
        self.pending_enter = None;
    }
    pub(super) fn detail_panel(&mut self, ctx: &Context) {
        let mut close = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let accent = self.accent();
        let mut save = false;
        let is_preview = self.preview.is_some();
        let desired = vec2(678., 440.);
        if (ctx.content_rect().size() - desired).length() > 1. {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(desired));
        }
        CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(20)).show(ctx,|ui|{
            ui.spacing_mut().item_spacing=vec2(10.,8.);
            ui.spacing_mut().button_padding=vec2(10.,6.);
            ui.visuals_mut().selection.bg_fill=Color32::from_rgb(44,64,81);
            ui.horizontal(|ui|{
                ui.label(RichText::new(if is_preview {"File preview"}else{"Settings"}).size(22.).strong().color(LIGHT));
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                    if ui.button("Back   Esc").clicked(){close=true;}
                    if !is_preview && ui.button(RichText::new("Save").color(accent)).clicked(){save=true;}
                });
            });
            ui.separator();
            if let Some(p)=&self.preview {
                ui.label(RichText::new(&p.item.title).strong().color(accent));
                ui.label(p.item.path.display().to_string());
                ui.horizontal(|ui|{
                    ui.label(RichText::new(&p.info).color(DIM));
                    if ui.button("Copy path").clicked(){ctx.copy_text(p.item.path.display().to_string());}
                });
                ui.separator();
                ScrollArea::both().show(ui,|ui|{
                    if p.text.is_empty(){ui.label("No plain text preview for this item.");}
                    else{ui.add(Label::new(RichText::new(&p.text).monospace().color(LIGHT)).selectable(true));}
                });
                return;
            }
            let Some(pref)=&mut self.prefs else{return;};
            ui.horizontal(|ui|{
                for (i,t) in ["Search","Appearance","Shortcuts","Commands","Help"].iter().enumerate(){
                    ui.selectable_value(&mut pref.tab,i,*t);
                }
            });
            if let Some(err)=pref.error {ui.colored_label(Color32::LIGHT_RED,err);}
            ui.add_space(4.);
            let s=&mut pref.draft;
            ScrollArea::vertical().id_salt(pref.tab).show(ui,|ui|{
                ui.set_width(ui.available_width());
                match pref.tab{
                    0=>{
                        ui.horizontal_wrapped(|ui|{
                            ui.label(RichText::new("Local drives").color(accent));
                            for &d in &pref.drives{
                                let mut on=!s.ignored.contains(d);
                                if ui.checkbox(&mut on,format!("{d}:")).changed(){
                                    if on{s.ignored.retain(|c|c!=d);}else{s.ignored.push(d);}
                                }
                            }
                        });
                        ui.checkbox(&mut s.live,"Update results as local files change");
                        ui.checkbox(&mut s.cache,"Keep a filename index in Local AppData for faster reopening");
                        ui.checkbox(&mut s.learn,"Use local launch counts to rank matching apps");
                        ui.checkbox(&mut s.hide_on_open,"Hide QuickShell after opening a result");
                        ui.horizontal(|ui|{
                            ui.label("Release index after hiding");
                            for (n,label) in [(0,"Immediately"),(30,"30 sec"),(120,"2 min"),(600,"10 min")] {ui.selectable_value(&mut s.idle,n,label);}
                        });
                        ui.separator();
                        ui.horizontal(|ui|{
                            ui.label(RichText::new("Excluded folders").color(accent));
                            if ui.button("Add folder…").clicked() && let Some(p)=rfd::FileDialog::new().pick_folder() && !s.exclusions.contains(&p){s.exclusions.push(p);}
                        });
                        s.exclusions.retain(|p|ui.horizontal(|ui|{
                            let keep=!ui.small_button("Remove").clicked();
                            ui.label(p.display().to_string());keep
                        }).inner);
                    }
                    1=>{
                        ui.label(RichText::new("Layout").color(accent));
                        ui.horizontal(|ui|{for t in [Theme::Classic,Theme::Legacy,Theme::Dev]{ui.selectable_value(&mut pref.theme,t,t.name());}});
                        ui.label(RichText::new("Accent").color(accent));
                        ui.horizontal(|ui|{
                            for (i,title) in ["Theme","Mint","Sky","Lilac","Amber","Rose"].iter().enumerate(){
                                ui.selectable_value(&mut s.accent,i,RichText::new(*title).color(if i==0 {LIGHT}else{COLORS[i]}));
                            }
                        });
                        ui.label(RichText::new("Interface scale").color(accent));
                        ui.horizontal(|ui|{for n in [90,100,110,125]{ui.selectable_value(&mut s.scale,n,format!("{n}%"));}});
                        ui.add_space(8.);
                        ui.label("Save to apply the selected layout, accent and scale.");
                    }
                    2=>{
                        ui.label(RichText::new("Show QuickShell").color(accent));
                        ui.horizontal(|ui|{for (i,k) in KEYS.iter().enumerate(){ui.selectable_value(&mut s.shortcut,i,*k);}});
                        ui.separator();
                        for (keys,action) in [
                            ("Ctrl + ,","Settings"),("F1","Help"),("F3","Preview"),("F5","Refresh index"),
                            ("F8","Switch theme"),("Ctrl + O","Choose or reset location"),
                            ("Ctrl + Enter","Reveal in Explorer"),("Ctrl + Shift + P","Copy selected path"),("Ctrl + Q","Quit QuickShell")] {
                            ui.horizontal(|ui|{
                                ui.add_sized([136.,20.],Label::new(RichText::new(keys).monospace().color(accent)));
                                ui.label(action);
                            });
                        }
                    }
                    3=>{
                        ui.label(RichText::new("Local shells").strong().color(accent));
                        ui.checkbox(&mut s.commands,"Enable CMD and PowerShell in every theme");
                        ui.label("Use cmd or ps followed by a space. Enter runs the command with your Windows permissions. Disable to always search for these names.");
                        ui.separator();
                        ui.checkbox(&mut s.recall,"Keep up to 30 commands in memory until exit");
                        ui.label("Arguments may contain sensitive information. Disabling commands or history clears recall on save.");
                        if ui.add_enabled(!self.recall.is_empty(),Button::new(format!("Clear history now ({})",self.recall.len()))).clicked(){
                            self.recall.clear();self.cursor=None;self.draft.clear();
                        }
                    }
                    _=>{
                        ui.label(RichText::new(concat!("QuickShell   ",env!("CARGO_PKG_VERSION"))).size(19.).color(accent));
                        ui.label("Browse search examples, shell controls, shortcuts and privacy settings.");
                        if ui.button("Open guide    F1").clicked(){self.help=Some(Default::default());ctx.request_repaint();}
                        ui.separator();
                        ui.label("Local filename cache");
                        if let Some(path)=windows::cache_path(){ui.label(RichText::new(path.display().to_string()).small().color(DIM));}
                    }
                }
            });
        });
        if save && let Some(mut prefs) = self.prefs.take() {
            let old = &self.engine.settings;
            let s = &prefs.draft;
            let change_key = s.shortcut != old.shortcut;
            if change_key && !self.tray.register(s.shortcut) {
                self.tray.register(old.shortcut);
                prefs.error = Some("That shortcut is already taken. Choose a different one.");
                self.prefs = Some(prefs);
                return;
            }
            if s.save().is_err() {
                if change_key {
                    self.tray.register(old.shortcut);
                }
                prefs.error = Some("Could not save settings beside QuickShell.exe.");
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
            self.switch_theme(ctx, prefs.theme);
            if rebuild {
                self.engine.scan(self.scope.clone());
            }
            self.search();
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
