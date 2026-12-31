use super::*;
use crate::search::Item;
use std::{path::Path, sync::Arc};

#[derive(Default)]
pub(super) struct Palette {
    filter: String,
    row: usize,
}
const COMMANDS: [(&str, &str); 21] = [
    ("Settings", "Ctrl + ,"),
    ("Pins & aliases", ""),
    ("Index diagnostics", ""),
    ("Change appearance", ""),
    ("Refresh index", "F5"),
    ("Choose or reset folder", "Ctrl + O"),
    ("Classic theme", ""),
    ("Legacy theme", ""),
    ("Dev theme", ""),
    ("Help", "F1"),
    ("Preview selection", "F3"),
    ("Copy selected path", "Ctrl + Shift + P"),
    ("Pin or unpin selection", ""),
    ("Switch windows", "Ctrl + J"),
    ("Saved shortcuts and global hotkeys", ""),
    ("Save current search", ""),
    ("Create workspace", ""),
    ("Calculator history", ""),
    ("System controls", ""),
    ("Export settings", ""),
    ("Import settings", ""),
];
impl Launcher {
    pub(super) fn palette_panel(&mut self, ctx: &Context) {
        let accent = self.accent();
        let pal = self.palette.as_mut().unwrap();
        let mut chosen = None;
        let key = |k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let close = key(Key::Escape);
        let (up, down, enter) = (key(Key::ArrowUp), key(Key::ArrowDown), key(Key::Enter));
        let size = vec2(590., 420.);
        if (ctx.content_rect().size() - size).length() > 1. {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        }
        CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(18))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(8., 5.);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Quick actions")
                            .font(legacy::heading(20.))
                            .color(accent),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new("Esc   Back").color(DIM));
                    });
                });
                let field = ui.add(
                    TextEdit::singleline(&mut pal.filter)
                        .hint_text("Find an action…")
                        .desired_width(f32::INFINITY)
                        .margin(Margin::same(8)),
                );
                field.request_focus();
                if field.changed() {
                    pal.row = 0;
                }
                let text = pal.filter.to_lowercase();
                let rows: Vec<_> = COMMANDS
                    .iter()
                    .enumerate()
                    .filter(|(i, (label, _))| {
                        (!(10..=12).contains(i) || self.hits.len() > 0)
                            && label.to_lowercase().contains(&text)
                    })
                    .collect();
                if rows.is_empty() {
                    ui.label("No matching actions.");
                    return;
                }
                pal.row = pal.row.min(rows.len() - 1);
                if up {
                    pal.row = (pal.row + rows.len() - 1) % rows.len();
                }
                if down {
                    pal.row = (pal.row + 1) % rows.len();
                }
                if enter {
                    chosen = Some(rows[pal.row].0);
                }
                ScrollArea::vertical().id_salt("palette").show(ui, |ui| {
                    for (n, (id, (label, keys))) in rows.iter().enumerate() {
                        let (r, response) = ui.allocate_exact_size(
                            vec2(ui.available_width() - 10., 30.),
                            Sense::click(),
                        );
                        let selected = n == pal.row;
                        if selected && (up || down || field.changed()) {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            chosen = Some(*id);
                        }
                        if selected || response.hovered() {
                            ui.painter().rect_filled(
                                r,
                                5,
                                if selected {
                                    accent.gamma_multiply(0.16)
                                } else {
                                    PANEL
                                },
                            );
                        }
                        ui.painter().text(
                            r.left_center() + vec2(10., 0.),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(14.),
                            if selected { accent } else { LIGHT },
                        );
                        ui.painter().text(
                            r.right_center() - vec2(10., 0.),
                            Align2::RIGHT_CENTER,
                            keys,
                            FontId::monospace(12.),
                            DIM,
                        );
                    }
                });
            });
        if close || chosen.is_some() {
            self.palette = None;
            ctx.request_repaint();
        }
        if close {
            return;
        }
        let Some(id) = chosen else { return };
        match id {
            0..=3 => {
                self.preferences();
                self.prefs.as_mut().unwrap().tab = [0, 5, 6, 2][id];
            }
            4 => self.reload(),
            5 => self.location(),
            6..=8 => self.switch_theme(ctx, [Theme::Classic, Theme::Legacy, Theme::Dev][id - 6]),
            9 => self.help = Some(Default::default()),
            13 => self.windows_panel(),
            14 => self.panel = Some(hub::Panel::Library),
            15 => self.new_entry(0),
            16 => self.new_entry(1),
            17 => self.panel = Some(hub::Panel::History),
            18 => self.panel = Some(hub::Panel::Power),
            19 => self.export(),
            20 => self.import(),
            _ => {
                if let Some(item) = self.hits.get(self.selected) {
                    match id {
                        10 => self.preview = Some(extras::Preview::new(item)),
                        11 => self.copy_result(ctx, item.path.display().to_string()),
                        _ => self.toggle_pin(item),
                    }
                }
            }
        }
    }

    pub(super) fn toggle_pin(&mut self, item: Arc<Item>) {
        let mut s = self.engine.settings.clone();
        let links = &mut s.links;
        if let Some(l) = links.iter_mut().find(|l| l.item.path == item.path) {
            l.pinned = !l.pinned;
        } else if links.len() < 64 {
            links.push(crate::settings::Link {
                item,
                pinned: true,
                alias: String::new(),
            });
        } else {
            self.message = Some("Remove a saved item first.");
            return;
        }
        if links.iter().filter(|l| l.pinned).count() > 10 {
            self.message = Some("Pin up to 10 items.");
            return;
        }
        links.retain(|l| l.pinned || !l.alias.is_empty());
        if s.save().is_err() {
            self.message = Some("Could not save pins.");
            return;
        }
        self.engine.settings = s;
        self.search();
    }

    pub(super) fn home(&self) -> Results {
        let kind = TABS[self.tab].0;
        let recent = self.history.recent(&self.engine.index, kind);
        let mut items: Vec<_> = self
            .engine
            .settings
            .links
            .iter()
            .filter(|l| l.pinned && kind.is_none_or(|k| k == l.item.kind))
            .map(|l| l.item.clone())
            .collect();
        for item in recent.items {
            if items.iter().all(|p| p.path != item.path) {
                items.push(item);
            }
        }
        Results::recent(items)
    }
    pub(super) fn alias(&self) -> Option<Arc<Item>> {
        self.engine
            .settings
            .links
            .iter()
            .find(|l| {
                !l.alias.is_empty()
                    && l.alias.eq_ignore_ascii_case(self.input.trim())
                    && TABS[self.tab].0.is_none_or(|k| k == l.item.kind)
            })
            .map(|l| l.item.clone())
    }
    pub(super) fn browse_folder(&mut self, ctx: &Context, path: &Path) {
        let mut text = path.display().to_string();
        if !text.ends_with('\\') {
            text.push('\\');
        }
        self.input = text;
        self.tab = 0;
        self.console.clear();
        self.search();
        let id = Id::new("search-field");
        if let Some(mut state) = TextEdit::load_state(ctx, id) {
            state
                .cursor
                .set_char_range(Some(text::CCursorRange::one(text::CCursor::new(
                    self.input.chars().count(),
                ))));
            state.store(ctx, id);
        }
        ctx.request_repaint();
    }
}
