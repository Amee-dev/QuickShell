use crate::search::{Item, Kind};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub item: Arc<Item>,
    pub alias: String,
    pub pinned: bool,
}
pub fn valid_alias(s: &str) -> bool {
    s.len() <= 32
        && s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        && !matches!(
            s.to_ascii_lowercase().as_str(),
            "cmd" | "ps" | "powershell" | "uuid"
        )
}
pub fn valid_hotkey(n: usize) -> bool {
    n <= 2
        || ((1..=7).contains(&(n >> 8))
            && n >> 8 != 4
            && ((n as u8).is_ascii_uppercase()
                || (n as u8).is_ascii_digit()
                || n as u8 == 32
                || (112..=122).contains(&(n as u8))))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Palette {
    pub background: Option<[u8; 3]>,
    pub icons: Option<[u8; 3]>,
    pub text: Option<[u8; 3]>,
    pub selection: Option<[u8; 3]>,
}
const PALETTE_KEYS: [&str; 3] = ["colors_classic", "colors_legacy", "colors_dev"];

pub fn parse_color(v: &str) -> Option<[u8; 3]> {
    let v = v.strip_prefix('#').unwrap_or(v);
    if v.len() != 6 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(v, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

/// Saved searches and workspaces are data. Never interpret their contents as shell commands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shortcut {
    pub name: String,
    pub mode: usize,
    pub spec: String,
    pub key: Option<usize>,
}
pub const TYPES: [&str; 4] = ["Search", "Workspace", "Action", "Alias"];
pub const ACTIONS: [&str; 6] = [
    "Windows",
    "Settings",
    "Diagnostics",
    "Calculator history",
    "Quick actions",
    "Refresh index",
];
impl Shortcut {
    pub fn valid(&self) -> bool {
        valid_alias(&self.name)
            && self.spec.len() <= 8192
            && !self.spec.contains(['\0', '\t', '\r'])
            && self.key.is_none_or(valid_hotkey)
            && match self.mode {
                0 => {
                    !self.spec.trim().is_empty()
                        && !self.spec.contains('\n')
                        && crate::command::parse(self.spec.trim()).is_none()
                }
                1 => {
                    (1..=16).contains(&self.spec.lines().count())
                        && self.spec.lines().all(|s| {
                            let s = s.trim();
                            let p = Path::new(s);
                            crate::windows::registered(p)
                                || valid_alias(s)
                                || (p.is_absolute() && !s.starts_with(r"\"))
                                || (s.starts_with("https://")
                                    && s.len() > 8
                                    && !s.contains(char::is_whitespace))
                        })
                }
                2 => ACTIONS.contains(&self.spec.as_str()),
                3 => valid_alias(&self.spec),
                _ => false,
            }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub portable: bool,
    pub pointer: bool,
    pub shortcuts: Vec<Shortcut>,
    pub live: bool,
    pub cache: bool,
    pub learn: bool,
    pub recall: bool,
    pub commands: bool,
    pub hide_on_open: bool,
    pub accent: usize,
    pub scale: u32,
    pub idle: u32,
    pub shortcut: usize,
    pub compact: bool,
    pub palettes: [Palette; 3],
    pub glass_classic: bool,
    pub glass_legacy: bool,
    pub glass_opacity: u8,
    pub glass_blur: bool,
    pub glass_fog: u8,
    pub rgb: [u8; 3],
    pub links: Vec<Link>,
    pub ignored: String,
    pub exclusions: Vec<PathBuf>,
}
pub const GLASS_OPACITY: std::ops::RangeInclusive<u8> = 5..=98;
const DEFAULT_OPACITY: u8 = 68;

impl Default for Settings {
    fn default() -> Self {
        Self {
            live: true,
            portable: false,
            pointer: true,
            shortcuts: Vec::new(),
            cache: true,
            learn: true,
            recall: true,
            commands: true,
            hide_on_open: true,
            accent: 0,
            scale: 100,
            idle: 30,
            shortcut: 0,
            compact: false,
            palettes: Default::default(),
            glass_classic: false,
            glass_legacy: false,
            glass_opacity: DEFAULT_OPACITY,
            glass_blur: true,
            glass_fog: 0,
            rgb: [106, 231, 193],
            links: Vec::new(),
            ignored: String::new(),
            exclusions: Vec::new(),
        }
    }
}
impl Settings {
    pub fn reset_glass_finish(&mut self) {
        self.glass_opacity = DEFAULT_OPACITY;
        self.glass_blur = true;
        self.glass_fog = 0;
    }

    fn path() -> io::Result<PathBuf> {
        crate::data::path("quickshell-settings.txt")
    }
    pub fn load() -> Self {
        Self::path()
            .map(|p| Self::load_from(&p))
            .unwrap_or_default()
    }
    fn load_from(path: &Path) -> Self {
        let read = |p: &Path| fs::read_to_string(p).ok().filter(|t| Self::valid(t));
        if let Some(text) = read(path) {
            let backup = path.with_extension("bak");
            if !backup.exists() {
                let _ = replace(&backup, &text);
            }
            return Self::parse(&text);
        }
        if let Some(text) = read(&path.with_extension("bak")) {
            let _ = replace(path, &text);
            return Self::parse(&text);
        }
        Self::default()
    }
    pub(crate) fn valid(text: &str) -> bool {
        if let Some(rest) = text.strip_prefix("qs5=") {
            let Some((tag, body)) = rest.split_once('\n') else {
                return false;
            };
            return tag.parse::<u64>().ok() == Some(checksum(body));
        }
        text.lines()
            .any(|l| matches!(l, "live=true" | "live=false"))
            && text.lines().any(|l| l.starts_with("scale="))
    }
    pub(crate) fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k {
                "portable" => s.portable = v == "true",
                "pointer" => s.pointer = v == "true",
                "entry" if s.shortcuts.len() < 32 => {
                    let mut f = v.splitn(4, '\t');
                    if let (Some(name), Some(mode), Some(key), Some(spec)) =
                        (f.next(), f.next(), f.next(), f.next())
                    {
                        let item = Shortcut {
                            name: name.into(),
                            mode: mode.parse().unwrap_or(99),
                            key: key.parse().ok(),
                            spec: spec.replace('\t', "\n"),
                        };
                        if item.valid()
                            && !s
                                .shortcuts
                                .iter()
                                .any(|v| v.name.eq_ignore_ascii_case(name))
                        {
                            s.shortcuts.push(item);
                        }
                    }
                }
                "live" => s.live = v != "false",
                "cache" => s.cache = v != "false",
                "learn" => s.learn = v != "false",
                "hide_on_open" => s.hide_on_open = v != "false",
                "commands" => s.commands = v != "false",
                "recall" => s.recall = v != "false",
                "scale" => s.scale = v.parse::<u32>().unwrap_or(100).clamp(90, 125),
                "accent" => s.accent = v.parse::<usize>().unwrap_or(0).min(6),
                "shortcut" => {
                    s.shortcut = v
                        .parse::<usize>()
                        .ok()
                        .filter(|&n| valid_hotkey(n))
                        .unwrap_or(2)
                }
                key if PALETTE_KEYS.contains(&key) => {
                    if let Some(i) = PALETTE_KEYS.iter().position(|k| *k == key) {
                        let mut cols = v.split(',').map(parse_color);
                        let mut next = || cols.next().flatten();
                        s.palettes[i] = Palette {
                            background: next(),
                            icons: next(),
                            text: next(),
                            selection: next(),
                        };
                    }
                }
                "glass_classic" => s.glass_classic = v == "true",
                "glass_opacity" => {
                    s.glass_opacity = v
                        .parse::<i32>()
                        .unwrap_or(i32::from(DEFAULT_OPACITY))
                        .clamp(
                            i32::from(*GLASS_OPACITY.start()),
                            i32::from(*GLASS_OPACITY.end()),
                        ) as u8
                }
                "glass_fog" => s.glass_fog = v.parse::<i32>().unwrap_or(0).clamp(0, 100) as u8,
                "glass_blur" => s.glass_blur = v != "false",
                "glass_legacy" => s.glass_legacy = v == "true",
                "compact" => s.compact = v == "true",
                "rgb" => {
                    if let Ok(n) = u32::from_str_radix(v, 16) {
                        s.rgb = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
                    }
                }
                "link" if s.links.len() < 64 => {
                    let parts: Vec<_> = v.splitn(5, '\t').collect();
                    if let [kind, pin, alias, title, path] = parts.as_slice() {
                        let path = PathBuf::from(path);
                        if !(path.is_absolute()
                            || (*kind == "0" && crate::windows::registered(&path)))
                            || title.is_empty()
                            || (!alias.is_empty() && !valid_alias(alias))
                        {
                            continue;
                        }
                        let kind = match *kind {
                            "0" => Kind::App,
                            "1" => Kind::Folder,
                            "2" => Kind::File,
                            _ => continue,
                        };
                        s.links.push(Link {
                            item: Arc::new(Item {
                                title: title.to_string(),
                                path,
                                kind,
                            }),
                            pinned: *pin == "1",
                            alias: alias.to_string(),
                        });
                    }
                }
                "idle" => s.idle = v.parse::<u32>().unwrap_or(30).min(600),
                "ignore" => {
                    s.ignored = v
                        .chars()
                        .filter(char::is_ascii_alphabetic)
                        .map(|c| c.to_ascii_uppercase())
                        .collect()
                }
                "exclude" if PathBuf::from(v).is_absolute() => s.exclusions.push(v.into()),
                _ => {}
            }
        }
        s
    }
    pub(crate) fn encode(&self) -> String {
        let mut text = format!(
            "live={}\ncache={}\nlearn={}\nrecall={}\nscale={}\naccent={}\nidle={}\nignore={}\n",
            self.live,
            self.cache,
            self.learn,
            self.recall,
            self.scale,
            self.accent,
            self.idle,
            self.ignored
        );
        text.push_str(&format!(
            "portable={}\npointer={}\n",
            self.portable, self.pointer
        ));
        for e in &self.shortcuts {
            text.push_str(&format!(
                "entry={}\t{}\t{}\t{}\n",
                e.name,
                e.mode,
                e.key.map(|v| v.to_string()).unwrap_or_default(),
                e.spec.replace('\n', "\t")
            ));
        }
        text.push_str(&format!("hide_on_open={}\n", self.hide_on_open));
        text.push_str(&format!("commands={}\n", self.commands));
        text.push_str(&format!("shortcut={}\n", self.shortcut));
        text.push_str(&format!(
            "glass_classic={}\nglass_legacy={}\n",
            self.glass_classic, self.glass_legacy
        ));
        text.push_str(&format!(
            "glass_opacity={}\nglass_blur={}\nglass_fog={}\n",
            self.glass_opacity, self.glass_blur, self.glass_fog
        ));
        for (key, p) in PALETTE_KEYS.iter().zip(self.palettes) {
            if p == Palette::default() {
                continue;
            }
            use std::fmt::Write;
            let _ = write!(text, "{key}=");
            for (i, value) in [p.background, p.icons, p.text, p.selection]
                .into_iter()
                .enumerate()
            {
                if i != 0 {
                    text.push(',');
                }
                if let Some([r, g, b]) = value {
                    let _ = write!(text, "{r:02X}{g:02X}{b:02X}");
                }
            }
            text.push('\n');
        }
        let [r, g, b] = self.rgb;
        text.push_str(&format!(
            "compact={}\nrgb={r:02X}{g:02X}{b:02X}\n",
            self.compact
        ));
        for l in &self.links {
            text.push_str(&format!(
                "link={}\t{}\t{}\t{}\t{}\n",
                l.item.kind as u8,
                l.pinned as u8,
                l.alias,
                l.item.title,
                l.item.path.display()
            ));
        }
        for p in &self.exclusions {
            text.push_str(&format!("exclude={}\n", p.display()));
        }
        format!("qs5={}\n{text}", checksum(&text))
    }
    pub fn save(&self) -> io::Result<()> {
        self.save_to(&Self::path()?)
    }
    fn save_to(&self, path: &Path) -> io::Result<()> {
        let text = self.encode();
        replace(path, &text)?;
        // Keep a mirror of the latest choices, including disabled commands.
        let _ = replace(&path.with_extension("bak"), &text);
        Ok(())
    }
}
fn checksum(text: &str) -> u64 {
    text.bytes()
        .fold(1u64, |h, b| (h ^ u64::from(b)).wrapping_mul(1099511628211))
}
fn replace(path: &Path, text: &str) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text)?;
    fs::rename(tmp, path)
}
#[test]
fn recover_saved_preferences() {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("prefs-{}.txt", std::process::id()));
    let mut s = Settings {
        shortcut: 0x351,
        commands: false,
        compact: true,
        glass_legacy: true,
        glass_opacity: 22,
        glass_blur: false,
        glass_fog: 44,
        accent: 6,
        rgb: [42, 77, 91],
        ..Default::default()
    };
    s.links.push(Link {
        item: Arc::new(Item {
            kind: Kind::Folder,
            title: "games".into(),
            path: r"D:\My Games".into(),
        }),
        pinned: true,
        alias: "gm".into(),
    });
    s.save_to(&p).unwrap();
    fs::write(&p, "qs5=bad\ncommands=true").unwrap();
    assert_eq!(Settings::load_from(&p), s);
    assert_eq!(fs::read_to_string(&p).unwrap(), s.encode());
    fs::remove_file(p.with_extension("bak")).unwrap();
    fs::remove_file(p).unwrap();
}

#[test]
fn preferences_are_bounded_and_accept_paths_with_spaces() {
    let s = Settings::parse(
        "live=false\nshortcut=9\nscale=300\nidle=999999\naccent=9\nignore=d:\nexclude=D:\\My Games\nexclude=../other",
    );
    assert!(!s.live);
    assert_eq!((s.shortcut, s.scale, s.idle, s.accent), (2, 125, 600, 6));
    assert_eq!(s.ignored, "D");
    assert_eq!(s.exclusions, vec![PathBuf::from(r"D:\My Games")]);
}

#[test]
fn packaged_app_pins_keep_aliases() {
    let s = Settings::parse(
        "link=0\t1\tex\tExample\tshell:AppsFolder\\Example_1234567890123!App\nlink=1\t1\tbad\tInvalid\tshell:AppsFolder\\Example_1234567890123!App",
    );
    assert_eq!(s.links.len(), 1);
    assert!(s.links[0].pinned);
    assert_eq!(s.links[0].alias, "ex");
    assert_eq!(Settings::parse(&s.encode()), s);
}

#[test]
fn glass_defaults_and_limits() {
    let s = Settings::parse("glass_legacy=true");
    assert!(s.glass_blur && s.glass_opacity == 68 && s.glass_fog == 0);
    assert_eq!(Settings::parse("glass_fog=182").glass_fog, 100);
    assert_eq!(Settings::parse("glass_fog=-42").glass_fog, 0);
    for (raw, want) in [("-1", 5), ("500", 98), ("bad", 68), ("37", 37)] {
        assert_eq!(
            Settings::parse(&format!("glass_opacity={raw}")).glass_opacity,
            want
        );
    }
}
#[test]
fn new_preferences_preserve_defaults_and_round_trip() {
    let mut s = Settings::parse("scale=110");
    assert!(s.hide_on_open && s.commands);
    s.commands = false;
    s.hide_on_open = false;
    assert_eq!(Settings::parse(&s.encode()), s);
}

#[test]
fn palette_roundtrip_keeps_empty_channels_and_layouts_separate() {
    let s = Settings::parse("colors_dev=#091120,FF0088,invalid,234567\ncolors_classic=,,F0EEEE,");
    assert_eq!(s.palettes[2].icons, Some([255, 0, 136]));
    assert_eq!(s.palettes[2].text, None);
    assert_eq!(s.palettes[0].text, Some([240, 238, 238]));
    assert_eq!(s.palettes[1], Palette::default());
    assert_eq!(Settings::parse(&s.encode()), s);
    assert!(parse_color("+00fff").is_none());
}
