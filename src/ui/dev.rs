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
            .frame(egui::Frame::new().fill(BAR))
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
                    self.accent(),
                );
                p.text(
                    r.left_center() + vec2(37., 0.),
                    Align2::LEFT_CENTER,
                    "quickshell.exe",
                    mono(14.),
                    TEXT,
                );
                self.theme_picker(ui, r.right_center() - vec2(119., 0.));
                self.chrome(ui, r);
            });
        TopBottomPanel::bottom("dev-status")
            .exact_height(28.)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(BAR))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let p = ui.painter();
                let mode = Rect::from_min_size(r.min, vec2(82., r.height()));
                p.rect_filled(mode, 0, self.accent());
                p.text(
                    mode.center(),
                    Align2::CENTER_CENTER,
                    self.dev_command()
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
                    } else if self.dev_command().is_some() {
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
                    .fill(BLACK)
                    .inner_margin(Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                ui.visuals_mut().text_cursor.stroke = Stroke::new(2_f32, self.accent());
                ui.visuals_mut().selection.bg_fill = ACTIVE;
                self.prompt(ui);
                if self.dev_command().is_some() {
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
                if self.dev_command().is_some() {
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
        if let Some((shell, _)) = self.dev_command() {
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
            self.accent(),
        );
        field.min.x += 22.;
        self.field(ui, field);
    }

    fn command_output(&mut self, ui: &mut Ui) {
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        let running = self.console.running();
        let idle = self.console.status.is_empty();
        let status = if running && self.message.is_some() {
            self.message.unwrap_or_default()
        } else if idle {
            "Enter to run   ↑ ↓ history"
        } else {
            &self.console.status
        };
        let color = if running || idle {
            GOLD
        } else if status == "Exit 0" {
            self.accent()
        } else {
            Color32::LIGHT_RED
        };
        let mut message = format!("# {status}");
        if self.console.truncated {
            message.push_str(" · first 256 KiB shown");
        }
        let mut clip = head;
        clip.max.x -= 170.;
        ui.painter().with_clip_rect(clip).text(
            head.left_center() + vec2(2., 0.),
            Align2::LEFT_CENTER,
            message,
            mono(13.),
            color,
        );
        let action = |id: &str, offset: f32, text: &str, color: Color32| {
            let rect =
                Rect::from_center_size(head.right_center() - vec2(offset, 0.), vec2(74., 26.));
            let r = ui
                .interact(rect, Id::new(id), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            ui.painter()
                .rect_filled(rect, 2, if r.hovered() { ACTIVE } else { BAR });
            ui.painter()
                .text(rect.center(), Align2::CENTER_CENTER, text, mono(13.), color);
            r.clicked()
        };
        if !self.console.text.is_empty() && action("copy-result", 122., "Copy", CYAN) {
            ui.ctx().copy_text(self.console.text.clone());
        }
        if action(
            "run-stop",
            39.,
            if running {
                "Stop"
            } else if idle {
                "Run"
            } else {
                "Re-run"
            },
            if running {
                Color32::LIGHT_RED
            } else {
                self.accent()
            },
        ) {
            if running {
                self.console.stop();
            } else {
                self.run_command();
            }
        }
        if idle {
            ui.label(
                RichText::new("Runs locally with your Windows permissions. No interactive input.")
                    .font(mono(13.))
                    .color(MUTED),
            );
        } else if self.console.text.is_empty() {
            ui.label(
                RichText::new(if running {
                    "Waiting for output…"
                } else {
                    "No output."
                })
                .font(mono(13.))
                .color(MUTED),
            );
        } else {
            ScrollArea::both()
                .id_salt("command-output")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add(
                        Label::new(
                            RichText::new(&self.console.text)
                                .font(mono(14.))
                                .color(TEXT),
                        )
                        .extend()
                        .selectable(true),
                    );
                });
        }
    }

    fn output(&mut self, ui: &mut Ui) {
        let recent = self.input.trim().is_empty();
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
        let p = ui.painter();
        let total = self.hits.total;
        let n = self.hits.len();
        let caption = if self.busy || (self.engine.scanning && !recent && n == 0) {
            "scanning...".to_owned()
        } else if recent {
            if self.tab > 1 {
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
                let hint = if self.scope.is_some() {
                    "No matches here. Ctrl+O searches all drives."
                } else {
                    "No matches. Try a shorter name or press F5 to refresh."
                };
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new(hint).font(mono(13.)).color(MUTED))
                });
            }
            return;
        }
        let mut clicked = None;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, 31., n, |ui, range| {
                if self.scroll {
                    let y = ui.next_widget_position().y
                        + (self.selected as f32 - range.start as f32) * 31.;
                    ui.scroll_to_rect(
                        Rect::from_min_size(pos2(ui.min_rect().left(), y), vec2(1., 31.)),
                        None,
                    );
                }
                for i in range {
                    let item = self.hits.get(i).expect("visible result");
                    let (r, row) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::click());
                    let row = row
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(item.path.display().to_string());
                    extras::actions(&row, item.clone(), &mut self.action);
                    if row.clicked() {
                        clicked = Some(i);
                    }
                    let p = ui.painter();
                    let selected = i == self.selected;
                    if selected || row.hovered() {
                        p.rect_filled(r, 0, if selected { ACTIVE } else { BAR });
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
                        if selected { ">" } else { " " },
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
                    let title = p.with_clip_rect(clip.intersect(p.clip_rect())).text(
                        c + vec2(158., 0.),
                        Align2::LEFT_CENTER,
                        &item.title,
                        mono(14.),
                        if selected { self.accent() } else { TEXT },
                    );
                    let path = if item.kind == Kind::Folder {
                        item.path.as_path()
                    } else {
                        item.path.parent().unwrap_or(&item.path)
                    }
                    .to_string_lossy();
                    let start = title.right().max(c.x + 319.) + 14.;
                    let room = ((clip.right() - start) / 7.6) as usize;
                    if room > 7 {
                        let detail = path
                            .char_indices()
                            .rev()
                            .nth(room - 3)
                            .map(|(i, _)| format!("…{}", &path[i..]))
                            .unwrap_or_else(|| path.to_string());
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
