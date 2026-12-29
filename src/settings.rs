use std::{fs, io, path::PathBuf};
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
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
    pub ignored: String,
    pub exclusions: Vec<PathBuf>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            live: true,
            cache: true,
            learn: true,
            recall: true,
            commands: true,
            hide_on_open: true,
            accent: 0,
            scale: 100,
            idle: 30,
            shortcut: 0,
            ignored: String::new(),
            exclusions: Vec::new(),
        }
    }
}
impl Settings {
    fn path() -> io::Result<PathBuf> {
        crate::data::path("quickshell-settings.txt")
    }
    pub fn load() -> Self {
        let text = Self::path()
            .and_then(fs::read_to_string)
            .unwrap_or_default();
        Self::parse(&text)
    }
    fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k {
                "live" => s.live = v != "false",
                "cache" => s.cache = v != "false",
                "learn" => s.learn = v != "false",
                "hide_on_open" => s.hide_on_open = v != "false",
                "commands" => s.commands = v != "false",
                "recall" => s.recall = v != "false",
                "scale" => s.scale = v.parse::<u32>().unwrap_or(100).clamp(90, 125),
                "accent" => s.accent = v.parse::<usize>().unwrap_or(0).min(5),
                "shortcut" => s.shortcut = v.parse::<usize>().unwrap_or(0).min(2),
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
    fn encode(&self) -> String {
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
        text.push_str(&format!("hide_on_open={}\n", self.hide_on_open));
        text.push_str(&format!("commands={}\n", self.commands));
        text.push_str(&format!("shortcut={}\n", self.shortcut));
        for p in &self.exclusions {
            text.push_str(&format!("exclude={}\n", p.display()));
        }
        text
    }
    pub fn save(&self) -> io::Result<()> {
        let text = self.encode();
        let path = Self::path()?;
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, text)?;
        fs::rename(tmp, path)
    }
}

#[test]
fn preferences_are_bounded_and_accept_paths_with_spaces() {
    let s = Settings::parse(
        "live=false\nshortcut=9\nscale=300\nidle=999999\naccent=9\nignore=d:\nexclude=D:\\My Games\nexclude=../other",
    );
    assert!(!s.live);
    assert_eq!((s.shortcut, s.scale, s.idle, s.accent), (2, 125, 600, 5));
    assert_eq!(s.ignored, "D");
    assert_eq!(s.exclusions, vec![PathBuf::from(r"D:\My Games")]);
}

#[test]
fn new_preferences_preserve_defaults_and_round_trip() {
    let mut s = Settings::parse("scale=110");
    assert!(s.hide_on_open && s.commands);
    s.commands = false;
    s.hide_on_open = false;
    assert_eq!(Settings::parse(&s.encode()), s);
}
