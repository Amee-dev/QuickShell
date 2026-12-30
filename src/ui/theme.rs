use super::*;
use std::{fs, io};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    Classic,
    #[default]
    Legacy,
    Dev,
}

impl Theme {
    const ALL: [Self; 3] = [Self::Classic, Self::Legacy, Self::Dev];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Legacy => "Legacy",
            Self::Dev => "Dev",
        }
    }

    pub(super) fn next(self) -> Self {
        match self {
            Self::Classic => Self::Legacy,
            Self::Legacy => Self::Dev,
            Self::Dev => Self::Classic,
        }
    }

    fn path() -> io::Result<PathBuf> {
        crate::data::path("quickshell-theme.txt")
    }

    fn parse(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|v| v.name().eq_ignore_ascii_case(value.trim()))
            .unwrap_or_default()
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(fs::read_to_string)
            .map(|value| Self::parse(&value))
            .unwrap_or_default()
    }

    fn save(self) -> io::Result<()> {
        fs::write(Self::path()?, self.name())
    }

    pub fn size(self, recent: bool, count: usize) -> Vec2 {
        let n = count as f32;
        match self {
            Self::Classic if recent && count == 0 => vec2(660., 186.),
            Self::Classic => vec2(660., 216. + n.clamp(1., 6.) * 54.),
            Self::Legacy if recent => vec2(708., if count <= 5 { 262. } else { 346. }),
            Self::Legacy => vec2(708., 134. + n.clamp(3., 6.) * 54.),
            Self::Dev => vec2(754., 174. + n.clamp(3., 9.) * 31.),
        }
    }
}

pub(super) fn load_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (name, base, files) in [
        ("heading", FontFamily::Proportional, &["seguisb.ttf"][..]),
        (
            "code",
            FontFamily::Monospace,
            &["CascadiaMono.ttf", "consola.ttf"][..],
        ),
    ] {
        let mut family = fonts.families[&base].clone();
        if let Some(root) = std::env::var_os("WINDIR") {
            let folder = PathBuf::from(root).join("Fonts");
            if let Some(bytes) = files
                .iter()
                .find_map(|name| fs::read(folder.join(name)).ok())
            {
                fonts
                    .font_data
                    .insert(name.into(), FontData::from_owned(bytes).into());
                family.insert(0, name.into());
            }
        }
        fonts.families.insert(FontFamily::Name(name.into()), family);
    }
    ctx.set_fonts(fonts);
}

impl Launcher {
    pub(super) fn switch_theme(&mut self, ctx: &Context, theme: Theme) {
        if self.theme == theme {
            return;
        }
        if self.console.running() {
            self.message = Some("Stop the running command before switching themes.");
            return;
        }

        self.theme = theme;
        self.search();
        self.scroll = true;
        self.pending_enter = None;
        if theme.save().is_err() {
            self.message = Some("Theme changed for this session only.");
        }
        ctx.request_repaint();
    }

    pub(super) fn theme_picker(&mut self, ui: &Ui, center: Pos2) {
        let rect = Rect::from_center_size(center, vec2(100., 26.));
        let response = ui
            .interact(rect, Id::new("theme-choice"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Choose theme · F8 to cycle");
        let p = ui.painter();
        let (_, font, corner) = match self.theme {
            Theme::Classic => (MINT, FontId::proportional(13.), 6),
            Theme::Legacy => (legacy::ACCENT, legacy::heading(13.), 8),
            Theme::Dev => (dev::GREEN, dev::mono(13.), 2),
        };
        let accent = self.accent();
        p.rect_filled(
            rect,
            corner,
            Color32::from_white_alpha(if response.hovered() { 26 } else { 14 }),
        );
        p.text(
            center - vec2(8., 0.),
            Align2::CENTER_CENTER,
            self.theme.name(),
            font,
            accent,
        );
        let v = center + vec2(33., 0.);
        p.line(
            vec![v - vec2(4., 2.), v + vec2(0., 2.), v + vec2(4., -2.)],
            Stroke::new(1.4_f32, accent),
        );
        Popup::menu(&response).width(136.).show(|ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            if ui
                .add_enabled(!self.console.running(), Button::new("Settings    Ctrl + ,"))
                .clicked()
            {
                self.preferences();
                ui.close();
            }
            if ui
                .add_enabled(
                    !self.console.running(),
                    Button::new("Quick actions    Ctrl+K"),
                )
                .clicked()
            {
                self.palette = Some(Default::default());
                self.pending_enter = None;
                ui.close();
            }
            ui.separator();
            if ui.button("Help      F1").clicked() {
                self.help = Some(Default::default());
                ui.close();
            }
            for theme in Theme::ALL {
                let color = match theme {
                    Theme::Classic => MINT,
                    Theme::Legacy => legacy::ACCENT,
                    Theme::Dev => dev::GREEN,
                };
                let title = if theme == self.theme {
                    format!("{}   ·   F8", theme.name())
                } else {
                    theme.name().to_owned()
                };
                if ui
                    .add_sized(
                        [132., 23.],
                        Button::new(RichText::new(title).color(color))
                            .selected(self.theme == theme),
                    )
                    .clicked()
                {
                    self.requested = Some(theme);
                    ui.close();
                }
            }
        });
    }

    pub(super) fn chrome(&self, ui: &Ui, bar: Rect) {
        for (i, symbol) in ["×", "−"].iter().enumerate() {
            let center = bar.right_center() - vec2(13. + 30. * i as f32, 0.);
            let rect = Rect::from_center_size(center, Vec2::splat(27.));
            let response = ui
                .interact(rect, Id::new(("chrome", i)), Sense::click())
                .on_hover_text("Hide to tray · Ctrl+Q to quit")
                .on_hover_cursor(CursorIcon::PointingHand);
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, 5, Color32::from_white_alpha(22));
            }
            ui.painter().text(
                center,
                Align2::CENTER_CENTER,
                *symbol,
                FontId::proportional(19.),
                DIM,
            );
            if response.clicked() {
                self.tray.hide(ui.ctx(), i == 0);
            }
        }
    }

    pub(super) fn location(&mut self) {
        if self.scope.is_some() {
            self.scope = None;
        } else if let Some(path) = rfd::FileDialog::new().pick_folder() {
            self.scope = Some(path);
        } else {
            return;
        }
        self.reload();
    }

    pub(super) fn status(&self) -> String {
        if self
            .copied_until
            .is_some_and(|t| t > std::time::Instant::now())
        {
            return "Copied to clipboard".into();
        }
        let ix = &self.engine.index;
        let scope = if self.scope.is_some() {
            "Folder"
        } else if self.engine.drives.len() > 10 || self.engine.drives.is_empty() {
            "Local"
        } else {
            &self.engine.drives
        };
        let count = ix.count.to_string();
        let formatted = count
            .chars()
            .enumerate()
            .fold(String::new(), |mut out, (i, c)| {
                if i != 0 && (count.len() - i).is_multiple_of(3) {
                    out.push(',');
                }
                out.push(c);
                out
            });
        if self.engine.scanning {
            format!("Indexing…  {formatted}")
        } else {
            format!("{scope}  ·  {formatted} indexed")
        }
    }

    pub(super) fn refresh_tip(&self) -> String {
        let n = self.engine.index.skipped;
        if n == 0 {
            "Refresh index · F5".into()
        } else {
            format!("Refresh index · F5\n{n} entries could not be read")
        }
    }

    pub(super) fn clear_history(&mut self) {
        self.history.clear();
        self.search();
        if self.history.save().is_err() {
            self.message = Some("Could not clear recent apps.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn themes_cycle_and_round_trip() {
        let mut t = Theme::Classic;
        for expected in Theme::ALL {
            assert_eq!(t, expected);
            assert_eq!(Theme::parse(t.name()), t);
            t = t.next();
        }
        assert_eq!(t, Theme::Classic);
        assert_eq!(Theme::parse("broken settings"), Theme::Legacy);
    }
}
