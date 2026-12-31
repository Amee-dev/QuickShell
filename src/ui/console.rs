use super::*;
impl Launcher {
    pub(super) fn command_output(&mut self, ui: &mut Ui) {
        let Some((shell, _)) = self.shell_command() else {
            return;
        };
        let terminal = self.theme == Theme::Dev;
        let label = |size| {
            if terminal {
                dev::mono(size)
            } else {
                FontId::proportional(size)
            }
        };
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        let running = self.console.running();
        let idle = self.console.status.is_empty();
        let status = if running && self.message.is_some() {
            self.message.unwrap_or_default()
        } else if idle {
            if self.engine.settings.recall {
                "Enter to run    Up/Down history"
            } else {
                "Enter to run"
            }
        } else {
            &self.console.status
        };
        let color = if running || idle || status == "Exit 0" {
            self.accent()
        } else {
            Color32::LIGHT_RED
        };
        let mut message = format!("{}   ·   {status}", shell.label());
        if self.console.truncated {
            message.push_str(" · first 256 KiB shown");
        }
        let mut clip = head;
        clip.max.x -= 170.;
        ui.painter().with_clip_rect(clip).text(
            head.left_center() + vec2(2., 0.),
            Align2::LEFT_CENTER,
            message,
            label(13.),
            color,
        );
        let action = |id: &str, offset: f32, text: &str, color: Color32| {
            let rect =
                Rect::from_center_size(head.right_center() - vec2(offset, 0.), vec2(74., 26.));
            let r = ui
                .interact(rect, Id::new(id), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().rect_filled(
                rect,
                if terminal { 2 } else { 6 },
                if r.hovered() {
                    self.accent().gamma_multiply(0.25)
                } else {
                    PANEL
                },
            );
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                label(13.),
                color,
            );
            r.clicked()
        };
        if !self.console.text.is_empty() && action("copy-result", 122., "Copy", self.accent()) {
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
                RichText::new(
                    "Runs once with your Windows permissions. Interactive input is unavailable.",
                )
                .font(label(13.))
                .color(DIM),
            );
        } else if self.console.text.is_empty() {
            ui.label(
                RichText::new(if running {
                    "Waiting for output…"
                } else {
                    "No output."
                })
                .font(label(13.))
                .color(DIM),
            );
        } else if !self.console.lines.is_empty() {
            let font = dev::mono(14.);
            let height = ui.fonts_mut(|f| f.row_height(&font));
            ScrollArea::both()
                .id_salt("large-output")
                .auto_shrink([false, false])
                .show_rows(ui, height, self.console.lines.len(), |ui, rows| {
                    for i in rows {
                        let line = &self.console.text[self.console.lines[i].clone()];
                        ui.add(
                            Label::new(
                                RichText::new(if line.is_empty() { " " } else { line })
                                    .font(font.clone())
                                    .color(self.palette_colors().ink(LIGHT)),
                            )
                            .extend()
                            .selectable(true),
                        );
                    }
                });
        } else {
            ScrollArea::both()
                .id_salt("command-output")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add(
                        Label::new(
                            RichText::new(&self.console.text)
                                .font(dev::mono(14.))
                                .color(self.palette_colors().ink(LIGHT)),
                        )
                        .extend()
                        .selectable(true),
                    );
                });
        }
    }
}
