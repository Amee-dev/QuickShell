use super::*;
use crate::settings::{Palette, Settings};

fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

// Retain hue when adapting arbitrary RGB choices to dark launcher surfaces.
fn readable([r, g, b]: [u8; 3], dark: bool) -> Color32 {
    let l = (54 * u32::from(r) + 183 * u32::from(g) + 19 * u32::from(b)) >> 8;
    let adapt = |c: u8| {
        let c = u32::from(c);
        (if dark && l > 46 {
            c * 46 / l
        } else if !dark && l < 158 {
            255 - (255 - c) * 97 / (255 - l)
        } else {
            c
        }) as u8
    };
    rgb([r, g, b].map(adapt))
}
impl Palette {
    pub(super) fn bg(self, default: Color32) -> Color32 {
        self.background.map_or(default, |c| readable(c, true))
    }
    pub(super) fn ink(self, default: Color32) -> Color32 {
        self.text.map_or(default, |c| readable(c, false))
    }
    pub(super) fn icon(self) -> Option<Color32> {
        self.icons.map(|c| readable(c, false))
    }
    pub(super) fn raised(self, default: Color32) -> Color32 {
        if self.background.is_some() {
            self.bg(default).lerp_to_gamma(Color32::WHITE, 0.055)
        } else {
            default
        }
    }
    pub(super) fn rail(self, default: Color32) -> Color32 {
        if self.background.is_some() {
            self.bg(default).lerp_to_gamma(Color32::BLACK, 0.28)
        } else {
            default
        }
    }
    pub(super) fn selected(self) -> Option<Color32> {
        self.selection.map(|c| readable(c, true))
    }
}
impl Launcher {
    pub(super) fn palette_colors(&self) -> Palette {
        self.theme.colors(&self.engine.settings)
    }
    pub(super) fn icon_ink(&self) -> Color32 {
        self.palette_colors()
            .icon()
            .unwrap_or_else(|| self.accent())
    }
}

use std::{fs, io};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    Classic,
    #[default]
    Legacy,
    Dev,
}

#[derive(Clone, Copy, PartialEq)]
pub struct GlassFrame {
    pub colors: [Color32; 2],
    pub blur: bool,
}
impl GlassFrame {
    pub(super) fn new(theme: Theme, a: Color32, s: &crate::settings::Settings) -> Self {
        let base = if theme == Theme::Classic {
            [9, 19, 23]
        } else {
            [18, 14, 30]
        };
        let custom = theme.colors(s);
        let tint = |n: u8, alpha| {
            if custom.background.is_some() {
                let c = custom
                    .bg(BG)
                    .lerp_to_gamma(a, if n == 7 { 0.10 } else { 0.0 });
                return Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha);
            }
            Color32::from_rgba_unmultiplied(
                base[0] + a.r() / n,
                base[1] + a.g() / n,
                base[2] + a.b() / n,
                alpha,
            )
        };
        // Taper the gradient at both ends so neither edge goes completely clear or solid.
        let mid = ((u16::from(s.glass_opacity) * 255 + 50) / 100) as u8;
        let spread = 15.min(mid / 2).min((255 - mid) / 2);
        // Mix a cool, neutral veil into the two premultiplied endpoints.
        // This attenuates detail without a second pass or a desktop capture.
        let mut colors = [tint(7, mid - spread), tint(32, mid + spread)];
        if s.glass_fog != 0 {
            let weight = f32::from(s.glass_fog) * 0.008;
            colors = colors.map(|c| c.lerp_to_gamma(Color32::from_rgb(68, 77, 92), weight));
        }
        Self {
            colors,
            blur: s.glass_blur,
        }
    }
}

impl Theme {
    const ALL: [Self; 3] = [Self::Classic, Self::Legacy, Self::Dev];

    pub(super) fn slot(self) -> usize {
        match self {
            Self::Classic => 0,
            Self::Legacy => 1,
            Self::Dev => 2,
        }
    }
    pub(super) fn colors(self, s: &Settings) -> Palette {
        s.palettes[self.slot()]
    }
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

    pub(super) fn glass(self, s: &crate::settings::Settings) -> bool {
        match self {
            Self::Classic => s.glass_classic,
            Self::Legacy => s.glass_legacy,
            Self::Dev => false,
        }
    }

    fn path() -> io::Result<PathBuf> {
        crate::data::path("quickshell-theme.txt")
    }

    pub(super) fn parse(value: &str) -> Self {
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
            if self.theme != Theme::Dev {
                let mut glass = self.theme.glass(&self.engine.settings);
                if ui
                    .checkbox(&mut glass, "Glass")
                    .on_hover_text("Frosted backdrop for this layout")
                    .changed()
                {
                    let s = &mut self.engine.settings;
                    if self.theme == Theme::Classic {
                        s.glass_classic = glass;
                    } else {
                        s.glass_legacy = glass;
                    }
                    if s.save().is_err() {
                        self.message = Some("Glass changed for this session only.");
                    }
                    ui.ctx().request_repaint();
                    ui.close();
                }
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
    fn glass_is_per_layout_and_dev_is_opaque() {
        let mut s = crate::settings::Settings::default();
        assert!(!Theme::Legacy.glass(&s));
        s.glass_classic = true;
        assert!(Theme::Classic.glass(&s) && !Theme::Legacy.glass(&s));
        s.glass_legacy = true;
        assert!(Theme::Legacy.glass(&s) && !Theme::Dev.glass(&s));
    }
    #[test]
    fn opacity_retains_original_default_and_scales_to_both_ends() {
        let mut s = crate::settings::Settings::default();
        let alpha = |s: &crate::settings::Settings| {
            GlassFrame::new(Theme::Classic, MINT, s)
                .colors
                .map(|c| c.a())
        };
        assert_eq!(alpha(&s), [158, 188]);
        s.glass_opacity = 5;
        assert_eq!(alpha(&s), [7, 19]);
        s.glass_opacity = 98;
        assert_eq!(alpha(&s), [248, 252]);
    }
    #[test]
    fn fog_softens_detail_without_switching_blur() {
        let mut s = crate::settings::Settings {
            glass_blur: false,
            glass_opacity: 12,
            ..Default::default()
        };
        let alpha =
            |s: &crate::settings::Settings| GlassFrame::new(Theme::Legacy, MINT, s).colors[0].a();
        let clear = alpha(&s);
        s.glass_fog = 50;
        let half = alpha(&s);
        s.glass_fog = 100;
        let full = GlassFrame::new(Theme::Legacy, MINT, &s);
        assert!(clear < half && half < full.colors[0].a() && !full.blur);
    }
    #[test]
    fn color_guardrails_preserve_dark_surfaces_and_light_ink() {
        let p = Palette {
            background: Some([255; 3]),
            icons: Some([0; 3]),
            text: Some([170, 250, 202]),
            ..Default::default()
        };
        assert_eq!(p.bg(BG), Color32::from_gray(46));
        assert_eq!(p.icon(), Some(Color32::from_gray(158)));
        assert_eq!(p.ink(LIGHT), Color32::from_rgb(170, 250, 202));
        assert_eq!(Palette::default().raised(PANEL), PANEL);
    }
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
