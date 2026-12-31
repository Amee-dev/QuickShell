use super::*;
pub(super) const INK: Color32 = Color32::from_rgb(244, 243, 251);
pub(super) const SUB: Color32 = Color32::from_rgb(163, 164, 184);
pub(super) const ACCENT: Color32 = Color32::from_rgb(189, 169, 255);
pub(super) const ACTIVE: Color32 = Color32::from_rgb(54, 46, 82);
pub(super) const FAINT: Color32 = Color32::from_rgb(37, 37, 49);
const BASE: Color32 = Color32::from_rgb(23, 23, 32);
const RAIL: Color32 = Color32::from_rgb(16, 16, 23);
const LINE: Color32 = Color32::from_rgb(48, 48, 61);
const SIDEBAR: f32 = 62.;

pub(super) fn heading(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heading".into()))
}

pub(super) fn q_logo(p: &Painter, logo: Pos2, ring: Color32, tail: Color32) {
    p.circle_stroke(logo, 10., Stroke::new(4_f32, ring));
    p.line_segment(
        [logo + vec2(3., 3.), logo + vec2(13., 13.)],
        Stroke::new(4_f32, tail),
    );
}

pub(super) fn glyph(p: &Painter, c: Pos2, i: usize, ink: Color32) {
    let pen = Stroke::new(1.5_f32, ink);
    let block = |x, y, w, h| Rect::from_center_size(c + vec2(x, y), vec2(w, h));
    match i {
        0 => {
            p.circle_stroke(c - vec2(2., 2.), 6., pen);
            p.line_segment([c + vec2(2., 2.), c + vec2(8., 8.)], pen);
        }
        1 => {
            for x in [-4.5, 4.5] {
                for y in [-4.5, 4.5] {
                    p.rect_stroke(block(x, y, 6.5, 6.5), 2, pen, StrokeKind::Inside);
                }
            }
        }
        2 => {
            p.rect_stroke(block(0., 0., 14., 18.), 2, pen, StrokeKind::Inside);
            for y in [-3., 1., 5.] {
                p.rect_filled(block(0., y, 7., 1.), 0, ink);
            }
        }
        3 => {
            p.rect_stroke(block(0., 1., 18., 13.), 2, pen, StrokeKind::Inside);
            p.rect_filled(block(-5., -6., 8., 4.), 1, ink);
        }
        _ => unreachable!("No such filter"),
    }
}

impl Launcher {
    pub(super) fn empty_legacy(&self, ui: &mut Ui) {
        let center = ui.available_rect_before_wrap().center() - vec2(0., 8.);
        let p = ui.painter();
        let (title, detail) = match self.tab {
            2 => ("Find a file", "Type part of a name or a pattern like *.pdf"),
            3 => ("Jump to a folder", "Try appdata, downloads or %temp%"),
            _ => (
                "No recent apps",
                "Apps you launch with QuickShell will appear here.",
            ),
        };
        p.circle_filled(center - vec2(0., 28.), 21., ACTIVE);
        glyph(p, center - vec2(0., 28.), self.tab, self.icon_ink());
        p.text(
            center + vec2(0., 17.),
            Align2::CENTER_CENTER,
            title,
            heading(19.),
            INK,
        );
        p.text(
            center + vec2(0., 45.),
            Align2::CENTER_CENTER,
            detail,
            FontId::proportional(14.),
            SUB,
        );
    }

    pub(super) fn recent_grid(&mut self, ui: &mut Ui) {
        let width = ui.available_width() / 5.;
        let origin = ui.available_rect_before_wrap().min + vec2(0., 10.);
        let mut clicked = None;
        for (i, item) in self.hits.items.iter().enumerate() {
            let rect = Rect::from_min_size(
                origin + vec2(width * (i % 5) as f32, 96. * (i / 5) as f32),
                vec2(width, 94.),
            )
            .shrink(3.);
            let row = ui
                .interact(rect, Id::new(("recent", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(&item.title);
            extras::actions(
                &row,
                true,
                &self.engine.settings,
                item.clone(),
                &mut self.action,
            );
            if row.clicked() {
                clicked = Some(i);
            }
            let p = ui.painter();
            if self.glass_frame.is_some() {
                p.rect(
                    rect,
                    12,
                    Color32::from_white_alpha(10),
                    Stroke::new(1_f32, Color32::from_white_alpha(24)),
                    StrokeKind::Inside,
                );
            }
            if i == self.selected || row.hovered() {
                p.rect_filled(
                    rect,
                    12,
                    if i == self.selected {
                        self.highlight(ACTIVE)
                    } else {
                        FAINT
                    },
                );
            }
            let center = rect.center() - vec2(0., 12.);
            if let Some(icon) = self.icons.as_mut().and_then(|icons| icons.get(&item.path)) {
                p.image(
                    icon.id(),
                    Rect::from_center_size(center, Vec2::splat(36.)),
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else {
                glyph(p, center, 1, self.accent());
            }
            let mut text = item.title.clone();
            let font = heading(13.);
            if p.layout_no_wrap(text.clone(), font.clone(), INK).size().x > rect.width() - 8. {
                while p
                    .layout_no_wrap(format!("{text}…"), font.clone(), INK)
                    .size()
                    .x
                    > rect.width() - 8.
                    && !text.is_empty()
                {
                    text.pop();
                }
                text.push('…');
            }
            p.text(
                rect.center() + vec2(0., 23.),
                Align2::CENTER_CENTER,
                text,
                font,
                self.palette_colors().ink(INK),
            );
        }
        if let Some(i) = clicked {
            self.selected = i;
            self.open(ui.ctx(), ui.input(|i| i.modifiers.ctrl));
        }
    }
}

impl Launcher {
    fn rail(&mut self, ui: &mut Ui) {
        let p = ui.painter();
        let origin = ui.max_rect().left_top();
        let logo = origin + vec2(31., 33.);
        let custom = self.palette_colors().icon();
        q_logo(p, logo, self.icon_ink(), custom.unwrap_or(INK));
        let drag = ui
            .interact(
                Rect::from_min_size(origin, vec2(SIDEBAR, 64.)),
                Id::new("rail-drag"),
                Sense::drag(),
            )
            .on_hover_text("QuickShell");
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if self.shell_command().is_some() {
            p.text(
                origin + vec2(31., 91.),
                Align2::CENTER_CENTER,
                ">_",
                dev::mono(20.),
                self.icon_ink(),
            );
            return;
        }
        for (i, (_, label)) in TABS.iter().enumerate() {
            let center = origin + vec2(31., 88. + i as f32 * 45.);
            let rect = Rect::from_center_size(center, Vec2::splat(38.));
            let response = ui
                .interact(rect, Id::new(("filter", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!("{label} · Tab"));
            let selected = i == self.tab;
            if selected || response.hovered() {
                p.rect_filled(
                    rect,
                    10,
                    if selected {
                        self.highlight(ACTIVE)
                    } else {
                        FAINT
                    },
                );
            }
            glyph(
                p,
                center,
                i,
                if selected {
                    self.icon_ink()
                } else {
                    custom.map_or(SUB, |ink| ink.lerp_to_gamma(SUB, 0.42))
                },
            );
            if response.clicked() {
                self.change_tab(i);
            }
        }
    }

    fn legacy_footer(&mut self, ui: &mut Ui) {
        let r = ui.max_rect();
        let p = ui.painter();
        let center = r.left_center();
        p.line_segment([r.left_top(), r.right_top()], Stroke::new(1_f32, LINE));
        let refresh = ui
            .interact(
                Rect::from_min_size(r.min, vec2(212., r.height())),
                Id::new("refresh"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(self.refresh_tip());
        let color = if self.engine.index.skipped > 0 {
            Color32::GOLD
        } else {
            self.accent()
        };
        p.circle_filled(center + vec2(22., 0.), 3.5, color);
        p.text(
            center + vec2(34., 0.),
            Align2::LEFT_CENTER,
            self.status(),
            FontId::proportional(12.),
            if refresh.hovered() { INK } else { SUB },
        );
        if refresh.clicked() {
            self.reload();
        }
        let end = r.right_center();
        let keys = if self.shell_command().is_some() {
            [
                (332., "Enter", 43., "Run"),
                (207., "Esc", 43., "Stop / clear"),
            ]
        } else {
            [
                (332., "Enter", 43., "Open"),
                (207., "Ctrl + Enter", 80., "Reveal"),
            ]
        };
        for (offset, label, width, action) in keys {
            let key = Rect::from_center_size(end - vec2(offset, 0.), vec2(width, 21.));
            p.rect_filled(key, 5, LINE);
            p.text(
                key.center(),
                Align2::CENTER_CENTER,
                label,
                heading(11.5),
                INK,
            );
            p.text(
                key.right_center() + vec2(7., 0.),
                Align2::LEFT_CENTER,
                action,
                FontId::proportional(12.),
                SUB,
            );
        }
        let location = Rect::from_center_size(end - vec2(53., 0.), vec2(91., 26.));
        let button = ui
            .interact(location, Id::new("scope"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(
                self.scope
                    .as_ref()
                    .map(|s| format!("Reset {} · Ctrl+O", s.display()))
                    .unwrap_or_else(|| "Choose folder · Ctrl+O".to_owned()),
            );
        if button.hovered() {
            p.rect_filled(location, 5, LINE);
        }
        glyph(
            p,
            location.left_center() + vec2(15., 0.),
            3,
            self.icon_ink(),
        );
        p.text(
            location.left_center() + vec2(32., 0.),
            Align2::LEFT_CENTER,
            if self.scope.is_some() {
                "Reset"
            } else {
                "Location"
            },
            heading(12.),
            self.accent(),
        );
        if !self.console.running() && button.clicked() {
            self.location();
        }
    }

    pub(super) fn legacy_panel(&mut self, ctx: &Context) {
        let glass = self.glass_frame.is_some();
        SidePanel::left("legacy-rail")
            .exact_width(SIDEBAR)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(if glass {
                Color32::from_black_alpha(65)
            } else {
                self.palette_colors().rail(RAIL)
            }))
            .show(ctx, |ui| self.rail(ui));
        TopBottomPanel::bottom("legacy-footer")
            .exact_height(39.)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(if glass {
                Color32::from_black_alpha(36)
            } else {
                self.palette_colors().bg(BASE)
            }))
            .show(ctx, |ui| self.legacy_footer(ui));
        CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(if glass {
                        Color32::TRANSPARENT
                    } else {
                        self.palette_colors().bg(BASE)
                    })
                    .inner_margin(Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                ui.visuals_mut().text_cursor.stroke.color = self.accent();
                ui.visuals_mut().selection.bg_fill = ACTIVE;
                let (bar, drag) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 62.), Sense::drag());
                if drag.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                glyph(
                    ui.painter(),
                    bar.left_center() + vec2(14., 0.),
                    0,
                    self.icon_ink(),
                );
                let mut field = bar.shrink2(vec2(36., 9.));
                field.max.x = bar.right() - 178.;
                self.field(ui, field);
                self.theme_picker(ui, bar.right_center() - vec2(119., 0.));
                self.chrome(ui, bar);
                ui.painter().line_segment(
                    [bar.left_bottom(), bar.right_bottom()],
                    Stroke::new(1_f32, LINE),
                );
                ui.add_space(5.);
                self.rows(ui);
            });
    }
}
