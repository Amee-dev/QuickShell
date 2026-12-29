//! The search contract has no GUI, Windows, or filesystem dependencies.
pub mod cache;
use std::{
    collections::{BinaryHeap, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    App,
    Folder,
    File,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Item {
    pub title: String,
    pub path: PathBuf,
    pub kind: Kind,
}

// Each block owns its leaf names in one buffer. Parent paths and their depths
// are stored once per directory. A block never exceeds the range of a u16 ID.
const BLOCK_SIZE: usize = 32_768;
struct Block {
    names: String,
    dir: Arc<Path>,
    depth: usize,
    rows: Vec<Row>,
    extras: Option<Box<Extras>>,
}

#[derive(Default)]
struct Extras {
    executables: Vec<u16>,
    large: Vec<u64>,
}
struct Row {
    end_kind: u32,
    mask: u32,
    // Small files store their exact byte count. The high bit selects
    // an entry in this block's sparse table of full 64-bit lengths.
    size: u32,
}
impl Row {
    // 32,768 leaf names of up to 255 Windows characters fit in 30 bits.
    fn end(&self) -> usize {
        (self.end_kind & 0x3fff_ffff) as usize
    }
    fn kind(&self) -> Kind {
        match self.end_kind >> 30 {
            0 => Kind::App,
            1 => Kind::Folder,
            _ => Kind::File,
        }
    }
}

// Absence of a required letter rules out a match. Collisions only cost a
// comparison. Non-ASCII names always use the Unicode case folding path.
fn letters(text: &str) -> u32 {
    let mut bits = 0;
    for b in text.bytes() {
        if !b.is_ascii() {
            return u32::MAX;
        }
        if b.is_ascii_alphanumeric() {
            bits |= 1 << (b & 31);
        }
    }
    bits
}

impl Block {
    fn compact(&mut self) {
        self.names.shrink_to_fit();
        self.rows.shrink_to_fit();
        if let Some(extra) = &mut self.extras {
            extra.executables.shrink_to_fit();
            extra.large.shrink_to_fit();
        }
    }
    fn size(&self, row: &Row) -> u64 {
        if row.size < (1 << 31) {
            row.size.into()
        } else {
            self.extras.as_ref().expect("large file table").large[(row.size & 0x7fff_ffff) as usize]
        }
    }
    fn push(&mut self, title: &str, kind: Kind, size: u64) {
        if kind == Kind::App {
            self.extras
                .get_or_insert_with(Default::default)
                .executables
                .push(self.rows.len() as u16);
        }
        let size = if size < 1 << 31 {
            size as u32
        } else {
            let table = &mut self.extras.get_or_insert_with(Default::default).large;
            let id = table.len() as u32;
            table.push(size);
            (1 << 31) | id
        };
        self.names.push_str(title);
        self.rows.push(Row {
            end_kind: self.names.len() as u32 | ((kind as u32) << 30),
            mask: letters(title),
            size,
        });
    }
    fn name(&self, i: usize) -> &str {
        let start = if i == 0 { 0 } else { self.rows[i - 1].end() };
        &self.names[start..self.rows[i].end()]
    }
    fn item(&self, i: usize) -> Arc<Item> {
        let row = &self.rows[i];
        let title = self.name(i);
        Arc::new(Item {
            title: title.into(),
            path: self.dir.join(title),
            kind: row.kind(),
        })
    }
}

#[derive(Default, Clone)]
pub struct Index {
    blocks: Vec<Arc<Block>>,
    places: HashMap<PathBuf, (Arc<Item>, &'static [&'static str])>,
    apps: HashMap<PathBuf, Arc<Item>>,
    pub count: usize,
    pub skipped: usize,
}

impl Index {
    pub fn place(&mut self, path: PathBuf, names: &'static [&'static str]) {
        if self.places.contains_key(&path) {
            return;
        }
        let item = Item {
            title: names[0].into(),
            path: path.clone(),
            kind: Kind::Folder,
        };
        self.places.insert(path, (Arc::new(item), names));
        self.count += 1;
    }

    pub fn add(&mut self, item: Item) {
        if item.kind == Kind::App {
            if self
                .apps
                .insert(item.path.clone(), Arc::new(item))
                .is_none()
            {
                self.count += 1;
            }
        } else {
            self.add_entry(
                item.path.parent().unwrap_or(Path::new("")),
                &item.title,
                item.kind,
            );
        }
    }

    pub fn compact_tail(&mut self) {
        if let Some(block) = self.blocks.last_mut().and_then(Arc::get_mut) {
            block.compact();
        }
    }

    pub fn add_entry(&mut self, parent: &Path, title: &str, kind: Kind) {
        self.add_sized(parent, title, kind, 0);
    }

    pub fn add_sized(&mut self, parent: &Path, title: &str, kind: Kind, size: u64) {
        self.add_shared(&Arc::from(parent), title, kind, size)
    }

    // The live directory map and every block for that directory share one allocation.
    pub fn add_shared(&mut self, parent: &Arc<Path>, title: &str, kind: Kind, size: u64) {
        if kind == Kind::Folder && self.places.contains_key(&parent.join(title)) {
            return;
        }
        if let Some(block) = self.blocks.last_mut().and_then(Arc::get_mut)
            && (Arc::ptr_eq(&block.dir, parent) || block.dir.as_os_str() == parent.as_os_str())
            && block.rows.len() < BLOCK_SIZE
        {
            block.push(title, kind, size);
        } else {
            self.compact_tail();
            let mut block = Block {
                dir: parent.clone(),
                depth: parent.components().count(),
                names: String::new(),
                rows: Vec::new(),
                extras: None,
            };
            block.push(title, kind, size);
            self.blocks.push(Arc::new(block));
        }
        self.count += 1;
    }

    pub fn replace_apps(&mut self, other: Self) {
        self.count = self.count - self.apps.len() + other.apps.len();
        self.apps = other.apps;
    }
    pub fn remove_directories(&mut self, remove: impl Fn(&Path) -> bool) {
        self.blocks.retain(|b| {
            if remove(&b.dir) {
                self.count -= b.rows.len();
                false
            } else {
                true
            }
        });
    }

    pub fn recent_app(&self, path: &Path) -> Option<Arc<Item>> {
        if let Some(app) = self.apps.get(path) {
            return Some(app.clone());
        }
        let name = path.file_name()?.to_str()?;
        let parent = path.parent()?;
        for block in &self.blocks {
            let Some(extra) = &block.extras else {
                continue;
            };
            for &id in &extra.executables {
                let i = id as usize;
                if block.name(i) == name && block.dir.as_ref() == parent {
                    return Some(block.item(i));
                }
            }
        }
        None
    }

    #[cfg(test)]
    pub fn search(&self, query: &Query) -> Results {
        self.search_until(query, || false).unwrap()
    }

    pub fn search_until(&self, query: &Query, cancelled: impl Fn() -> bool) -> Option<Results> {
        let mut result = Results::default();
        if query.text.is_empty() {
            return Some(result);
        }
        let mut best = BinaryHeap::new();
        let pattern = query.pattern;
        // The common extension pattern only needs the suffix, even for a
        // million matches. Avoid copying/lowercasing the rest of the name.
        let suffix = query
            .text
            .strip_prefix('*')
            .filter(|s| s.is_ascii() && !s.contains(['*', '?']));
        let mut special = Vec::new();
        if query.kind.is_none_or(|k| k == Kind::Folder) {
            for (item, aliases) in self.places.values() {
                let quality = if pattern {
                    query.quality(
                        &item
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_lowercase(),
                        false,
                    )
                } else {
                    aliases
                        .iter()
                        .filter_map(|a| query.quality(&a.to_lowercase(), false))
                        .min()
                        .map(|q| {
                            if q == Quality::Exact {
                                Quality::Shortcut
                            } else {
                                q
                            }
                        })
                };
                if let Some(q) = quality {
                    special.push((q, item));
                }
            }
        }
        if query.kind.is_none_or(|k| k == Kind::App) {
            for item in self.apps.values() {
                if let Some(q) = query.quality(&item.title.to_lowercase(), true) {
                    special.push((q, item));
                }
            }
        }
        for (q, item) in special {
            if !query.in_scope(item.path.parent().unwrap_or(&item.path))
                || query.ext.is_some()
                || query.size.is_some()
            {
                continue;
            }
            best.push(Ranked {
                key: (
                    q,
                    item.kind != Kind::App,
                    query.rank(&item.path),
                    item.title.len(),
                    item.path.components().count(),
                    &item.title,
                    &item.path,
                ),
                source: Source::Special(item),
            });
        }
        result.total = best.len();
        if !pattern {
            while best.len() > 50 {
                best.pop();
            }
        }
        let required = if query.text.is_ascii() {
            letters(&query.text)
        } else {
            0
        };
        let mut lower = String::new();
        for block in &self.blocks {
            if query.kind == Some(Kind::App)
                && block
                    .extras
                    .as_ref()
                    .is_none_or(|x| x.executables.is_empty())
            {
                continue;
            }
            if !query.in_scope(&block.dir) {
                continue;
            }
            let mut ids = Vec::new();
            for (i, row) in block.rows.iter().enumerate() {
                if i % 4096 == 0 && cancelled() {
                    return None;
                }
                if row.mask & required != required {
                    continue;
                }
                if let Some(kind) = query.kind
                    && kind != row.kind()
                    && !(kind == Kind::File && row.kind() == Kind::App)
                {
                    continue;
                }
                if let Some((op, bytes)) = query.size
                    && (row.kind() == Kind::Folder || !compare(block.size(row), op, bytes))
                {
                    continue;
                }
                let name = block.name(i);
                if let Some(ext) = &query.ext
                    && (row.kind() == Kind::Folder
                        || !name
                            .rsplit_once('.')
                            .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case(ext)))
                {
                    continue;
                }
                if let Some(suffix) = suffix
                    && (suffix.is_empty() || name.is_ascii())
                {
                    if name
                        .as_bytes()
                        .get(name.len().saturating_sub(suffix.len())..)
                        .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix.as_bytes()))
                    {
                        result.total += 1;
                        ids.push(i as u16);
                    }
                    continue;
                }
                if name.is_ascii() {
                    lower.clear();
                    lower.push_str(name);
                    lower.make_ascii_lowercase();
                } else {
                    lower = name.to_lowercase();
                }
                let Some(q) = query.quality(&lower, row.kind() == Kind::App) else {
                    continue;
                };
                result.total += 1;
                if pattern {
                    ids.push(i as u16);
                    continue;
                }
                let (dir, depth) = (block.dir.as_ref(), block.depth);
                let candidate = Ranked {
                    key: (
                        q,
                        row.kind() != Kind::App,
                        if row.kind() == Kind::App && !query.ranks.is_empty() {
                            query.rank(&dir.join(name))
                        } else {
                            0
                        },
                        name.len(),
                        depth + 1,
                        name,
                        dir,
                    ),
                    source: Source::Entry(block, i),
                };
                if best.len() < 50 {
                    best.push(candidate);
                } else if let Some(mut worst) = best.peek_mut()
                    && candidate < *worst
                {
                    *worst = candidate;
                }
            }
            if !ids.is_empty() {
                result.groups.push(Matches {
                    start: result.total - ids.len(),
                    block: block.clone(),
                    ids,
                });
            }
        }
        result.items = best
            .into_sorted_vec()
            .into_iter()
            .map(|r| match r.source {
                Source::Special(item) => item.clone(),
                Source::Entry(block, i) => block.item(i),
            })
            .collect();
        Some(result)
    }
}

struct Matches {
    start: usize,
    block: Arc<Block>,
    ids: Vec<u16>,
}

#[derive(Default)]
pub struct Results {
    pub items: Vec<Arc<Item>>,
    pub total: usize,
    groups: Vec<Matches>,
}
impl Results {
    pub fn recent(items: Vec<Arc<Item>>) -> Self {
        Self {
            total: items.len(),
            items,
            ..Default::default()
        }
    }
    pub fn len(&self) -> usize {
        if self.groups.is_empty() {
            self.items.len()
        } else {
            self.total
        }
    }
    pub fn position(&self, path: &Path) -> Option<usize> {
        if let Some(i) = self.items.iter().position(|r| r.path == path) {
            return Some(i);
        }
        let parent = path.parent()?;
        let name = path.file_name()?.to_str()?;
        self.groups
            .iter()
            .filter(|g| g.block.dir.as_ref() == parent)
            .find_map(|g| {
                g.ids
                    .iter()
                    .position(|&n| g.block.name(n as usize) == name)
                    .map(|i| g.start + i)
            })
    }
    pub fn get(&self, i: usize) -> Option<Arc<Item>> {
        if i < self.items.len() {
            return Some(self.items[i].clone());
        }
        let end = self.groups.partition_point(|g| g.start <= i);
        let group = self.groups.get(end.checked_sub(1)?)?;
        Some(group.block.item(*group.ids.get(i - group.start)? as usize))
    }
}

enum Source<'a> {
    Special(&'a Arc<Item>),
    Entry(&'a Block, usize),
}
struct Ranked<'a> {
    key: (Quality, bool, i32, usize, usize, &'a str, &'a Path),
    source: Source<'a>,
}
impl PartialEq for Ranked<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}
impl Eq for Ranked<'_> {}
impl PartialOrd for Ranked<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Ranked<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key.cmp(&other.key)
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
enum Quality {
    Shortcut,
    Exact,
    Prefix,
    Word,
    Contains,
    Initials,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Query {
    pub text: String,
    pub kind: Option<Kind>,
    compact: String,
    pattern: bool,
    drive: Option<u8>,
    ext: Option<String>,
    folder: Option<String>,
    size: Option<(char, u64)>,
    pub ranks: Vec<(PathBuf, u32)>,
}

impl Query {
    pub fn parse(input: &str, filter: Option<Kind>) -> Self {
        let text = input.trim().trim_matches('"').trim().to_lowercase();
        let mut drive = None;
        let mut ext = None;
        let mut folder = None;
        let mut size = None;
        let mut words = Vec::new();
        for word in text.split_whitespace() {
            if let Some(d) = word.strip_prefix("drive:").map(|d| d.trim_end_matches(':'))
                && d.len() == 1
                && d.as_bytes()[0].is_ascii_alphabetic()
            {
                drive = Some(d.as_bytes()[0]);
            } else if let Some(part) = word.strip_prefix("in:")
                && !part.is_empty()
            {
                folder = Some(part.replace('/', r"\"));
            } else if let Some(e) = word.strip_prefix("ext:").map(|e| e.trim_start_matches('.'))
                && !e.is_empty()
            {
                ext = Some(e.to_owned());
            } else if let Some(s) = word.strip_prefix("size:").and_then(parse_size) {
                size = Some(s);
            } else {
                words.push(word);
            }
        }
        let text = if drive.is_none() && ext.is_none() && size.is_none() && folder.is_none() {
            text
        } else if words.is_empty() {
            "*".into()
        } else {
            words.join(" ")
        };
        // An extension pattern in All targets files, even if a folder has the same suffix.
        let kind = filter.or_else(|| text.starts_with("*.").then_some(Kind::File));
        let pattern = text.contains(['*', '?']);
        let compact = text
            .strip_suffix(".exe")
            .unwrap_or(&text)
            .chars()
            .filter(|c| !separator(*c))
            .collect();
        Self {
            text,
            kind,
            compact,
            pattern,
            drive,
            folder,
            ext,
            size,
            ranks: Vec::new(),
        }
    }

    fn rank(&self, path: &Path) -> i32 {
        self.ranks
            .iter()
            .find(|(p, _)| p == path)
            .map_or(0, |(_, n)| -((*n).min(1_000_000) as i32))
    }
    fn in_scope(&self, path: &Path) -> bool {
        self.drive.is_none_or(|d| {
            let bytes = path.as_os_str().as_encoded_bytes();
            bytes.get(1) == Some(&b':') && bytes[0].eq_ignore_ascii_case(&d)
        }) && self.folder.as_ref().is_none_or(|part| {
            let dir = path.to_string_lossy();
            if dir.is_ascii() && part.is_ascii() {
                dir.as_bytes()
                    .windows(part.len())
                    .any(|w| w.eq_ignore_ascii_case(part.as_bytes()))
            } else {
                dir.to_lowercase().contains(part)
            }
        })
    }
    fn quality(&self, name: &str, app: bool) -> Option<Quality> {
        let mut q = self.text.as_str();
        if self.pattern {
            if let Some(suffix) = q.strip_prefix('*')
                && !suffix.contains(['*', '?'])
            {
                return name.ends_with(suffix).then_some(Quality::Exact);
            }
            return wildcard(q, name).then_some(Quality::Exact);
        }
        if app {
            let stem = name.strip_suffix(".exe").unwrap_or(name);
            if !self.compact.is_empty()
                && stem
                    .chars()
                    .filter(|c| !separator(*c))
                    .eq(self.compact.chars())
            {
                return Some(Quality::Exact);
            }
            if self.kind == Some(Kind::App) && !name.ends_with(".exe") && !self.compact.is_empty() {
                q = q.strip_suffix(".exe").unwrap_or(q);
            }
        }
        if q == name {
            return Some(Quality::Exact);
        }
        if name.starts_with(q) {
            return Some(Quality::Prefix);
        }
        let mut matched = false;
        for (pos, _) in name.match_indices(q) {
            if name[..pos].ends_with(|c: char| !c.is_alphanumeric()) {
                return Some(Quality::Word);
            }
            matched = true;
        }
        if matched {
            return Some(Quality::Contains);
        }
        if !app || self.kind == Some(Kind::File) || !name.contains(|c: char| !c.is_alphanumeric()) {
            return None;
        }
        let words = name
            .strip_suffix(".exe")
            .unwrap_or(name)
            .split(|c: char| !c.is_alphanumeric())
            .filter_map(|w| w.chars().next());
        (q.chars().count() > 1 && words.eq(q.chars())).then_some(Quality::Initials)
    }
}

fn parse_size(s: &str) -> Option<(char, u64)> {
    let (op, body) = match s.chars().next()? {
        op @ ('>' | '<' | '=') => (op, &s[1..]),
        _ => ('=', s),
    };
    let n = body
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(body.len());
    let unit = match &body[n..] {
        "" | "b" => 1.,
        "kb" | "kib" => 1024.,
        "mb" | "mib" => 1048576.,
        "gb" | "gib" => 1073741824.,
        "tb" | "tib" => 1099511627776.,
        _ => return None,
    };
    let v = body[..n].parse::<f64>().ok()? * unit;
    (v.is_finite() && v < u64::MAX as f64).then_some((op, v as u64))
}
fn compare(size: u64, op: char, bytes: u64) -> bool {
    match op {
        '>' => size > bytes,
        '<' => size < bytes,
        _ => size == bytes,
    }
}

fn separator(c: char) -> bool {
    matches!(c, ' ' | '-' | '_')
}

// Remember the last star and extend it one Unicode scalar at a time on mismatch.
fn wildcard(mut pattern: &str, mut name: &str) -> bool {
    let mut retry = None;
    while let Some(c) = name.chars().next() {
        match pattern.chars().next() {
            Some('*') => {
                pattern = &pattern[1..];
                retry = Some((pattern, name));
            }
            Some(p) if p == '?' || p == c => {
                pattern = &pattern[p.len_utf8()..];
                name = &name[c.len_utf8()..];
            }
            _ => {
                let Some((tail, start)) = retry else {
                    return false;
                };
                let Some(next) = start.chars().next() else {
                    return false;
                };
                name = &start[next.len_utf8()..];
                pattern = tail;
                retry = Some((tail, name));
            }
        }
    }
    pattern.trim_matches('*').is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(entries: &[(&str, Kind)]) -> Index {
        let mut ix = Index::default();
        for &(path, kind) in entries {
            let path = PathBuf::from(path);
            let title = path.file_name().unwrap().to_string_lossy().into_owned();
            ix.add(Item { title, kind, path });
        }
        ix
    }

    #[test]
    fn folder_shortcuts_are_unique_and_respect_filters() {
        let mut ix = Index::default();
        let path = PathBuf::from(r"C:\Profile\AppData");
        ix.place(path.clone(), &["AppData", "app data"]);
        ix.place(
            path.join("Roaming"),
            &["Roaming", "%appdata%", "appdata roaming"],
        );
        ix.add(Item {
            path: path.clone(),
            title: "AppData".into(),
            kind: Kind::Folder,
        });
        ix.add(Item {
            path: "elsewhere/AppData".into(),
            title: "AppData".into(),
            kind: Kind::Folder,
        });
        let hits = ix.search(&Query::parse("appdata", None));
        assert_eq!(hits.total, 3);
        assert_eq!(hits.items[0].path, path);
        assert_eq!(
            ix.search(&Query::parse("%APPDATA%", Some(Kind::Folder)))
                .items[0]
                .path,
            path.join("Roaming")
        );
        assert_eq!(
            ix.search(&Query::parse("appdata", Some(Kind::File))).total,
            0
        );
        assert_eq!(
            ix.search(&Query::parse("appdata", Some(Kind::App))).total,
            0
        );
        assert_eq!(ix.search(&Query::parse("", None)).total, 0);
    }

    #[test]
    fn no_suggestions_for_blank_queries() {
        let ix = index(&[("Calculator", Kind::App), ("report", Kind::File)]);
        for input in ["", " ", "\"\""] {
            for filter in [None, Some(Kind::App), Some(Kind::File)] {
                assert_eq!(ix.search(&Query::parse(input, filter)).total, 0);
            }
        }
    }

    #[test]
    fn exact_before_prefix_before_word_before_substring() {
        let ix = index(&[
            ("xnotes", Kind::File),
            ("my notes", Kind::File),
            ("notebook", Kind::Folder),
            ("Note", Kind::App),
        ]);
        let hits = ix.search(&Query::parse(" NOTE", None));
        let titles: Vec<_> = hits.items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Note", "notebook", "my notes", "xnotes"]);
    }

    #[test]
    fn identical_names_retain_paths_and_prefer_shallow() {
        let ix = index(&[("a/b/one.txt", Kind::File), ("c/one.txt", Kind::File)]);
        let q = Query::parse("one", None);
        let hits = ix.search(&q);
        assert_eq!(hits.total, 2);
        assert_eq!(hits.items.len(), 2);
        assert_eq!(hits.items[0].path, Path::new("c/one.txt"));
        assert_eq!(hits.items[1].path, Path::new("a/b/one.txt"));
    }

    #[test]
    fn plain_names_launch_apps_and_command_words_are_literal() {
        let ix = index(&[
            ("Notepad", Kind::App),
            ("notepad", Kind::Folder),
            ("notepad.txt", Kind::File),
            ("Open Office", Kind::App),
            ("Search Results.pdf", Kind::File),
        ]);
        for (input, expected) in [
            ("notepad", "Notepad"),
            ("open office", "Open Office"),
            ("search results", "Search Results.pdf"),
        ] {
            assert_eq!(
                ix.search(&Query::parse(input, None)).items[0].title,
                expected
            );
        }
    }

    #[test]
    fn wildcard_returns_every_pdf_including_duplicate_names_and_mixed_case() {
        let mut ix = index(&[
            ("fake.pdf", Kind::Folder),
            ("not.pdf.exe", Kind::File),
            ("Book.PDF", Kind::File),
        ]);
        for n in 0..180 {
            ix.add(Item {
                kind: Kind::File,
                title: "manual.pdf".into(),
                path: format!("dir{n}/manual.pdf").into(),
            });
        }
        let result = ix.search(&Query::parse("*.pdf", None));
        assert_eq!(result.total, 181);
        assert_eq!(result.len(), 181);
        assert!((0..result.len()).all(|i| result.get(i).unwrap().kind == Kind::File));
    }

    #[test]
    fn app_initials_and_exe_alias_only_select_app_targets() {
        let ix = index(&[
            ("Visual Studio Code", Kind::App),
            ("Version Status Copy", Kind::File),
            ("code.exe", Kind::File),
        ]);
        for query in ["vsc", "code.exe", "visual studio"] {
            let hits = ix.search(&Query::parse(query, Some(Kind::App)));
            assert_eq!(hits.items.len(), 1);
            assert_eq!(hits.items[0].kind, Kind::App);
        }
    }

    #[test]
    fn wildcard_is_anchored_unicode_aware_and_case_insensitive() {
        let ix = index(&[
            ("Café.PDF", Kind::File),
            ("cafés.pdf", Kind::File),
            ("café.pdf.exe", Kind::File),
            ("café.pdf", Kind::Folder),
        ]);
        assert_eq!(ix.search(&Query::parse("*.PDF", None)).len(), 2);
        let hits = ix.search(&Query::parse("C*f?.pdf", Some(Kind::File)));
        assert_eq!(hits.total, 1);
        assert_eq!(hits.get(0).unwrap().title, "Café.PDF");
        assert!(wildcard("*aa*b?c*", "aaaab中cx"));
        assert!(!wildcard("??", "é"));
    }

    #[test]
    fn large_index_keeps_late_exact_match_and_bounds_output() {
        let mut ix = Index::default();
        for i in 0..100_000 {
            let title = if i == 99_999 {
                "report".into()
            } else {
                format!("report-{i}.pdf")
            };
            ix.add(Item {
                path: PathBuf::from(&title),
                title,
                kind: Kind::File,
            });
        }
        let start = std::time::Instant::now();
        let hits = ix.search(&Query::parse("report", None));
        println!("100,000 matching names, top 50 in {:?}", start.elapsed());
        assert_eq!(hits.total, 100_000);
        assert_eq!(hits.items.len(), 50);
        assert_eq!(hits.items[0].title, "report");
    }

    #[test]
    fn executables_cross_drive_match_spacing_and_history() {
        let mut ix = Index::default();
        let main = Path::new(r"D:\Games\ELDEN RING\Game");
        ix.add_entry(
            Path::new(r"D:\Games\ELDEN RING\Fix\Game"),
            "eldenring.exe",
            Kind::App,
        );
        ix.add_entry(main, "eldenring.exe", Kind::App);
        ix.add_entry(
            Path::new(r"C:\Music"),
            "Elden Ring Soundtrack.exe",
            Kind::App,
        );
        ix.add_entry(Path::new(r"C:\Music"), "elden ring", Kind::Folder);
        for filter in [None, Some(Kind::App), Some(Kind::File)] {
            for q in ["ELDEN RING.EXE", "eldenring", "elden ring", "elden-ring"] {
                let hits = ix.search(&Query::parse(q, filter));
                let first = hits.get(0).unwrap();
                assert_eq!(first.path, main.join("eldenring.exe"));
                assert_eq!(ix.recent_app(&first.path).unwrap(), first);
            }
        }
        assert_eq!(ix.search(&Query::parse("*.exe", None)).len(), 3);
        assert_eq!(
            ix.search(&Query::parse("*.exe", Some(Kind::Folder))).len(),
            0
        );
        let snapshot = ix.clone();
        ix.add_entry(main, "a.exe", Kind::App);
        assert_eq!(snapshot.search(&Query::parse("*", None)).len(), 4);
        assert!(
            snapshot
                .search_until(&Query::parse("*", None), || true)
                .is_none()
        );
    }

    #[test]
    fn wildcard_access_spans_blocks_without_materializing_every_path() {
        let mut ix = Index::default();
        ix.add(Item {
            title: "App".into(),
            path: "App.lnk".into(),
            kind: Kind::App,
        });
        for n in 0..BLOCK_SIZE + 10 {
            ix.add_entry(Path::new("D:/Samples"), &format!("{n}.pdf"), Kind::File);
        }
        let hits = ix.search(&Query::parse("*", None));
        assert_eq!(hits.items.len(), 1);
        assert_eq!(hits.len(), BLOCK_SIZE + 11);
        for i in [1, BLOCK_SIZE, BLOCK_SIZE + 1, hits.len() - 1] {
            assert_eq!(hits.get(i).unwrap().title, format!("{}.pdf", i - 1));
        }
        assert!(hits.get(hits.len()).is_none());
        assert_eq!(
            hits.position(&hits.get(BLOCK_SIZE + 5).unwrap().path),
            Some(BLOCK_SIZE + 5)
        );
    }

    #[test]
    #[ignore = "Walks all local fixed drives on Windows"]
    fn live_drives() {
        use crate::windows;
        use std::sync::atomic::AtomicBool;
        use std::time::Instant;
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        let mut catalog = windows::programs(&cancel);
        let roots = windows::default_roots();
        println!(
            "Local roots: {:?}",
            roots
                .iter()
                .filter(|p| p.parent().is_none())
                .collect::<Vec<_>>()
        );
        let example = Path::new(r"D:\Games\ELDEN RING\Game\eldenring.exe");
        let mut first = None;
        catalog.walk(
            roots,
            false,
            &cancel,
            windows::windows_dir().as_deref(),
            |ix| {
                if first.is_none() && ix.recent_app(example).is_some() {
                    first = Some(start.elapsed());
                }
            },
        );
        let ix = catalog.index;
        let mut shared = 0;
        for b in &ix.blocks {
            let (key, _) = catalog.visited.get_key_value(b.dir.as_ref()).unwrap();
            assert!(Arc::ptr_eq(&b.dir, key));
            shared += key.as_os_str().len();
        }
        println!(
            "Shared {} directory blocks, {:.2} MiB of repeated path bytes avoided",
            ix.blocks.len(),
            shared as f64 / 1048576.
        );
        let bytes = ix
            .blocks
            .iter()
            .map(|b| {
                b.names.capacity()
                    + b.rows.capacity() * size_of::<Row>()
                    + b.extras.as_ref().map_or(0, |e| {
                        size_of::<Extras>() + e.executables.capacity() * 2 + e.large.capacity() * 8
                    })
                    + b.dir.as_os_str().len()
                    + size_of::<Block>()
            })
            .sum::<usize>();
        println!(
            "{} indexed, {} skipped in {:?}, first sample {:?}, block capacity {:.2} MiB",
            ix.count,
            ix.skipped,
            start.elapsed(),
            first,
            bytes as f64 / 1048576.
        );
        for q in [
            "elden ring.exe",
            "elden ring",
            "eldenring.exe",
            "notepad",
            "*.pdf",
            "*.exe",
            "*",
            "e",
        ] {
            let t = Instant::now();
            let hits = ix.search(&Query::parse(q, None));
            println!("{q}: {} matches in {:?}", hits.total, t.elapsed());
            if q.starts_with("elden") && example.is_file() {
                let top = hits.get(0).unwrap();
                println!("First result: {}", top.path.display());
                assert_eq!(top.path, example);
                assert_eq!(top.kind, Kind::App);
            }
            if q == "*" {
                assert_eq!(hits.len(), ix.count);
            }
        }
    }

    #[test]
    fn filters_compose_and_usage_never_overrides_relevance() {
        let mut ix = Index::default();
        for drive in [r"C:\", r"D:\"] {
            ix.add_sized(Path::new(drive), "Movie.MP4", Kind::File, 6_000_000_000);
            ix.add_sized(Path::new(drive), "mini.mp4", Kind::File, 32);
            ix.add_entry(Path::new(drive), "test.exe", Kind::App);
        }
        let r = ix.search(&Query::parse("ext:.mp4 drive:d size:>4gb", None));
        assert_eq!(r.len(), 1);
        assert_eq!(r.get(0).unwrap().path, Path::new(r"D:\Movie.MP4"));
        assert_eq!(ix.search(&Query::parse("mini size:<1.5KB", None)).len(), 2);
        let mut q = Query::parse("test", None);
        q.ranks.push((r"D:\test.exe".into(), 10));
        assert_eq!(ix.search(&q).items[0].path, Path::new(r"D:\test.exe"));
        ix.add_entry(Path::new(r"C:\"), "tes.exe", Kind::App);
        q.text = "tes".into();
        q.compact = "tes".into();
        assert_eq!(ix.search(&q).items[0].title, "tes.exe");
    }

    #[test]
    fn compact_sizes_keep_exact_byte_counts() {
        assert_eq!(size_of::<Row>(), 12);
        let mut block = Block {
            dir: Arc::from(Path::new("")),
            depth: 0,
            names: String::new(),
            rows: Vec::new(),
            extras: None,
        };
        let sizes = [0, 1, (1 << 31) - 1, 1 << 31, 55, 1 << 32, u64::MAX];
        for n in sizes {
            block.push("file", Kind::File, n);
        }
        for (r, n) in block.rows.iter().zip(sizes) {
            assert_eq!(block.size(r), n);
        }
    }

    #[test]
    fn parent_filter_combines_with_kind_drive_and_patterns() {
        let mut ix = Index::default();
        for dir in [r"D:\Games\Demo", r"D:\Archive", r"C:\Games"] {
            ix.add_entry(Path::new(dir), "sample.exe", Kind::App);
            ix.add_entry(Path::new(dir), "sample.pdf", Kind::File);
        }
        for filter in ["in:games drive:d *.exe", "in:games/demo sample"] {
            let hits = ix.search(&Query::parse(filter, Some(Kind::App)));
            assert_eq!(hits.len(), 1);
            assert_eq!(
                hits.get(0).unwrap().path,
                Path::new(r"D:\Games\Demo\sample.exe")
            );
        }
        assert_eq!(ix.search(&Query::parse("in:GAMES ext:PDF", None)).len(), 2);
    }
}
