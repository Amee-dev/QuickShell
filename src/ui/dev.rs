use super::*;

const BLACK: Color32 = Color32::from_rgb(10, 14, 16);
const BAR: Color32 = Color32::from_rgb(23, 29, 33);
const ACTIVE: Color32 = Color32::from_rgb(22, 55, 45);
pub(super) const GREEN: Color32 = Color32::from_rgb(107, 244, 166);
pub(super) const TEXT: Color32 = Color32::from_rgb(224, 236, 233);
pub(super) const MUTED: Color32 = Color32::from_rgb(141, 162, 164);
const CYAN: Color32 = Color32::from_rgb(103, 211, 248);
const GOLD: Color32 = Color32::from_rgb(249, 199, 109);
const PURPLE: Color32 = Color32::from_rgb(204, 160, 255);

pub(super) fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("code".into()))
}

impl Launcher {
    pub(super) fn dev_panel(&mut self, ctx: &Context) {
        TopBottomPanel::top("dev-title")
            .exact_height(36.)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(self.palette_colors().raised(BAR)))
            .show(ctx, |ui| {
                let (rect, drag) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
                if drag.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                let r = rect.shrink2(vec2(12., 0.));
                let p = ui.painter();
                p.text(
                    r.left_center() + vec2(6., 0.),
                    Align2::LEFT_CENTER,
                    ">_",
                    mono(16.),
                    self.icon_ink(),
                );
                p.text(
                    r.left_center() + vec2(37., 0.),
                    Align2::LEFT_CENTER,
                    "quickshell.exe",
                    mono(14.),
                    self.palette_colors().ink(TEXT),
                );
                self.theme_picker(ui, r.right_center() - vec2(119., 0.));
                self.chrome(ui, r);
            });
        TopBottomPanel::bottom("dev-status")
            .exact_height(28.)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(self.palette_colors().raised(BAR)))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let p = ui.painter();
                let mode = Rect::from_min_size(r.min, vec2(82., r.height()));
                p.rect_filled(mode, 0, self.accent());
                p.text(
                    mode.center(),
                    Align2::CENTER_CENTER,
                    self.shell_command()
                        .map_or("SEARCH", |(shell, _)| shell.label()),
                    mono(13.),
                    BLACK,
                );
                let refresh = ui
                    .interact(
                        Rect::from_min_size(mode.right_top(), vec2(231., 28.)),
                        Id::new("dev-refresh"),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(self.refresh_tip());
                p.text(
                    mode.right_center() + vec2(14., 0.),
                    Align2::LEFT_CENTER,
                    self.status(),
                    mono(12.),
                    if refresh.hovered() {
                        self.accent()
                    } else {
                        TEXT
                    },
                );
                if refresh.clicked() {
                    self.reload();
                }
                p.text(
                    r.right_center() - vec2(14., 0.),
                    Align2::RIGHT_CENTER,
                    if self.console.running() {
                        "Esc stop   Copy output with the button above"
                    } else if self.shell_command().is_some() {
                        "Enter run   Esc clear   Ctrl+O location"
                    } else {
                        "Tab filter   Enter open   Ctrl+Enter reveal   F8 theme"
                    },
                    mono(12.),
                    MUTED,
                );
            });
        CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(self.palette_colors().bg(BLACK))
                    .inner_margin(Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                ui.visuals_mut().text_cursor.stroke = Stroke::new(2_f32, self.accent());
                ui.visuals_mut().selection.bg_fill = ACTIVE;
                self.prompt(ui);
                if self.shell_command().is_some() {
                    self.command_output(ui);
                } else if self.answer.is_some() {
                    self.answer_row(ui);
                } else {
                    self.output(ui);
                }
            });
    }

    fn prompt(&mut self, ui: &mut Ui) {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
        let p = ui.painter();
        let c = bar.left_center() + vec2(2., 4.);
        let user = p.text(c, Align2::LEFT_CENTER, "qs@local", mono(15.), self.accent());
        let path = self
            .scope
            .as_ref()
            .map(|s| s.display().to_string())
            .unwrap_or_else(|| {
                if self.shell_command().is_some() {
                    "~".into()
                } else {
                    self.engine.drives.clone()
                }
            });
        let location = Rect::from_min_size(user.right_top() + vec2(9., -2.), vec2(305., 26.));
        let scope = ui
            .interact(location, Id::new("dev-scope"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(if self.scope.is_some() {
                format!("Reset {path} · Ctrl+O")
            } else {
                "Choose folder · Ctrl+O".to_owned()
            });
        p.with_clip_rect(location.intersect(p.clip_rect())).text(
            c + vec2(user.width() + 10., 0.),
            Align2::LEFT_CENTER,
            &path,
            mono(15.),
            if scope.hovered() { TEXT } else { CYAN },
        );
        if !self.console.running() && scope.clicked() {
            self.location();
        }
        if let Some((shell, _)) = self.shell_command() {
            p.text(
                bar.right_center() + vec2(-4., 4.),
                Align2::RIGHT_CENTER,
                match shell {
                    Shell::Cmd => "cmd.exe",
                    Shell::PowerShell => "Windows PowerShell",
                },
                mono(14.),
                GOLD,
            );
        } else {
            for (i, (_, label)) in TABS.iter().enumerate() {
                let center = bar.right_center() + vec2(-283. + 79. * i as f32, 4.);
                let rect = Rect::from_center_size(center, vec2(78., 26.));
                let tab = ui
                    .interact(rect, Id::new(("dev-filter", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let (color, text) = if i == self.tab {
                    (GOLD, format!("[{}]", label.to_lowercase()))
                } else {
                    (
                        if tab.hovered() { TEXT } else { MUTED },
                        label.to_lowercase(),
                    )
                };
                p.text(center, Align2::CENTER_CENTER, text, mono(14.), color);
                if tab.clicked() {
                    self.change_tab(i);
                }
            }
        }
        let (mut field, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        ui.painter().text(
            field.left_center() + vec2(2., 0.),
            Align2::LEFT_CENTER,
            "$",
            mono(19.),
            self.icon_ink(),
        );
        field.min.x += 22.;
        self.field(ui, field);
    }

    fn output(&mut self, ui: &mut Ui) {
        let recent = self.input.trim().is_empty();
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
        let p = ui.painter();
        let total = self.hits.total;
        let n = self.hits.len();
        let caption = if self.busy || (self.engine.scanning && !recent && n == 0) {
            "scanning...".to_owned()
        } else if self.hits.suggested {
            "did you mean?".into()
        } else if recent {
            if self.has_pins() {
                format!("pinned + recent ({n})")
            } else if self.tab > 1 {
                "type a file or folder name".to_owned()
            } else {
                format!("recent apps ({n})")
            }
        } else if total > n {
            format!("showing {n} of {total} matches")
        } else {
            format!("{total} match{}", if total == 1 { "" } else { "es" })
        };
        p.text(
            head.left_center() + vec2(2., 0.),
            Align2::LEFT_CENTER,
            format!("# {caption}"),
            mono(13.),
            MUTED,
        );
        if let Some(msg) = self.message {
            p.text(
                head.right_center(),
                Align2::RIGHT_CENTER,
                msg,
                mono(12.),
                Color32::LIGHT_RED,
            );
        } else if recent && n > 0 {
            let rect = Rect::from_center_size(head.right_center() - vec2(40., 0.), vec2(80., 24.));
            let clear = ui
                .interact(rect, Id::new("dev-clear"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "[clear]",
                mono(13.),
                if clear.hovered() { TEXT } else { MUTED },
            );
            if clear.clicked() {
                self.clear_history();
                return;
            }
        }
        if n == 0 {
            if !recent && !self.busy && !self.engine.scanning {
                let hint = self.no_matches();
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new(hint).font(mono(13.)).color(MUTED))
                });
            }
            return;
        }
        let row_h = self.row_height();
        let mut clicked = None;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_h, n, |ui, range| {
                if self.scroll {
                    let y = ui.next_widget_position().y
                        + (self.selected as f32 - range.start as f32) * row_h;
                    ui.scroll_to_rect(
                        Rect::from_min_size(pos2(ui.min_rect().left(), y), vec2(1., row_h)),
                        None,
                    );
                }
                for i in range {
                    let item = self.hits.get(i).expect("visible result");
                    let (r, row) =
                        ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    let row = path_tip(row, &item);
                    extras::actions(
                        &row,
                        recent,
                        &self.engine.settings,
                        item.clone(),
                        &mut self.action,
                    );
                    if row.clicked() {
                        clicked = Some(i);
                    }
                    let p = ui.painter();
                    let selected = i == self.selected;
                    if selected || row.hovered() {
                        p.rect_filled(
                            r,
                            0,
                            if selected {
                                self.highlight(ACTIVE)
                            } else {
                                self.palette_colors().raised(BAR)
                            },
                        );
                    }
                    let c = r.left_center();
                    let (kind, color) = match item.kind {
                        Kind::App => ("app", PURPLE),
                        Kind::Folder => ("dir", CYAN),
                        Kind::File => ("file", GOLD),
                    };
                    p.text(
                        c + vec2(5., 0.),
                        Align2::LEFT_CENTER,
                        if recent
                            && self
                                .engine
                                .settings
                                .links
                                .iter()
                                .any(|l| l.pinned && l.item.path == item.path)
                        {
                            "*"
                        } else if selected {
                            ">"
                        } else {
                            " "
                        },
                        mono(15.),
                        self.accent(),
                    );
                    p.text(
                        c + vec2(72., 0.),
                        Align2::RIGHT_CENTER,
                        format!("{:02}", i + 1),
                        mono(12.),
                        MUTED,
                    );
                    p.text(
                        c + vec2(82., 0.),
                        Align2::LEFT_CENTER,
                        kind,
                        mono(13.),
                        color,
                    );
                    let center = c + vec2(139., 0.);
                    if let Some(icon) = self.icons.as_mut().and_then(|icons| icons.get(&item.path))
                    {
                        p.image(
                            icon.id(),
                            Rect::from_center_size(center, Vec2::splat(18.)),
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    }
                    let mut clip = r;
                    clip.max.x -= 35.;
                    let title = self.paint_title(
                        &p.with_clip_rect(clip.intersect(p.clip_rect())),
                        c + vec2(158., 0.),
                        &item.title,
                        mono(14.),
                        if selected && recent {
                            self.accent()
                        } else {
                            self.palette_colors().ink(TEXT)
                        },
                    );
                    let path = if windows::registered(&item.path) {
                        std::path::Path::new("Windows app")
                    } else if item.kind == Kind::Folder {
                        item.path.as_path()
                    } else {
                        item.path.parent().unwrap_or(&item.path)
                    }
                    .to_string_lossy();
                    let start = title.right().max(c.x + 319.) + 14.;
                    let room = ((clip.right() - start) / 7.6) as usize;
                    if room > 7 {
                        let detail = compact_path(&path, room - 1);
                        p.with_clip_rect(clip.intersect(p.clip_rect())).text(
                            pos2(start, c.y),
                            Align2::LEFT_CENTER,
                            detail,
                            mono(12.),
                            MUTED,
                        );
                    }
                }
            });
        self.scroll = false;
        if let Some(i) = clicked {
            self.selected = i;
            self.open(ui.ctx(), ui.input(|i| i.modifiers.ctrl));
        }
    }
}
