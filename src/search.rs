//! In-memory filename search. The UI submits a [Query] against an immutable [Index].
//!
//! Ranked queries count every hit but retain only the best [RANKED_LIMIT] items.
//! Wildcards keep all matches by referencing index blocks and optional row IDs.
//! The separate [cache] module serializes listings, never active search results.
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

// Pack consecutive directory listings into bounded, immutable snapshot blocks.
// The on-disk format still stores one listing at a time (including older, larger ones).
const RANKED_LIMIT: usize = 50;
const BLOCK_SIZE: usize = 2048;
const MAX_NAMES: usize = (1 << 14) - 1;
const INDIRECT: usize = (1 << 16) - BLOCK_SIZE;
#[derive(Default)]
struct Block {
    // Page zero is local. Other pages are shared immutable bytes, never other
    // blocks, so sharing cannot retain old rows, file sizes or directory paths.
    pages: Vec<Arc<String>>,
    raw_len: usize,
    max_size: u64,
    sizes: Vec<u16>,
    // A uniform block needs only one day. Zero means unknown.
    days: Vec<u16>,
    dirs: Vec<Directory>,
    rows: Vec<Row>,
    extras: Option<Box<Extras>>,
}

struct Directory {
    path: Arc<Path>,
    start: u16,
    end: u16,
    depth: u16,
    has_app: bool,
    mask: u32,
}
impl Directory {
    fn range(&self) -> std::ops::Range<usize> {
        self.start as usize..self.end as usize
    }
}

#[derive(Default)]
struct Extras {
    executables: Vec<u16>,
    large: Vec<u64>,
}
struct Row {
    mask: u32,
    // 14 bits offset, 10 bits byte length minus one, 6 bits page, 2 bits kind.
    name_kind: u32,
}
impl Row {
    fn kind(&self) -> Kind {
        match self.name_kind >> 30 {
            0 => Kind::App,
            1 => Kind::Folder,
            _ => Kind::File,
        }
    }
}

// A bounded, build-only lookup table. Every hit is verified byte for byte.
// Collisions or a full page list simply fall back to storing the name locally.
#[derive(Default)]
pub(crate) struct Builder {
    slots: Vec<u32>,
    tail: Block,
    local: String,
    rows: usize,
}
impl Builder {
    // Mutable buffers stay private until a block or a progress snapshot is ready.
    // No atomic ownership checks or copying of strings on the per-file path.
    pub fn flush(&mut self, index: &mut Index) {
        if self.tail.rows.is_empty() {
            return;
        }
        let mut block = std::mem::take(&mut self.tail);
        block
            .pages
            .insert(0, Arc::new(std::mem::take(&mut self.local)));
        block.compact();
        index.blocks.push(Arc::new(block));
    }
    #[cfg(test)]
    pub fn add(&mut self, index: &mut Index, dir: &Arc<Path>, title: &str, kind: Kind, size: u64) {
        self.add_dated(index, dir, title, kind, size, 0)
    }
    pub fn add_dated(
        &mut self,
        index: &mut Index,
        dir: &Arc<Path>,
        title: &str,
        kind: Kind,
        size: u64,
        day: u16,
    ) {
        if kind == Kind::Folder
            && !index.places.is_empty()
            && index.places.contains_key(&dir.join(title))
        {
            return;
        }
        if title.is_empty() || title.len() > 1024 {
            index.issue(dir, "Unsupported filename length");
            return;
        }
        if self.tail.rows.len() >= BLOCK_SIZE || self.tail.raw_len + title.len() > MAX_NAMES {
            self.flush(index);
        }
        let address = self.find(&index.blocks, title).unwrap_or_else(|| {
            let start = self.local.len();
            self.local.push_str(title);
            start as u32
        });
        self.tail.append(dir, title, kind, size, address);
        self.tail.push_day(day);
        self.rows += 1;
        index.count += 1;
    }

    fn find(&mut self, previous: &[Arc<Block>], title: &str) -> Option<u32> {
        let bytes = title.as_bytes();
        if self.rows < 2048 || previous.len() >= (1 << 18) - 1 || bytes.len() < 8 {
            return None;
        }
        if self.slots.is_empty() {
            self.slots.resize(1 << 18, 0);
        }
        let mut h = bytes.len() as u64;
        for &chunk in bytes.as_chunks::<8>().0 {
            h = (h ^ u64::from_le_bytes(chunk)).wrapping_mul(0x9e3779b185ebca87);
        }
        let last = u64::from_le_bytes(bytes[bytes.len() - 8..].try_into().unwrap());
        let hash = (h.rotate_left(23) ^ last).wrapping_mul(0x9e3779b185ebca87);
        let slot = &mut self.slots[(hash >> 46) as usize];
        let id = (*slot >> 14) as usize;
        let start = *slot as usize & MAX_NAMES;
        if id > 0 && id <= previous.len() {
            let page = &previous[id - 1].pages[0];
            if page.as_bytes().get(start..start + bytes.len()) == Some(bytes) {
                let block = &mut self.tail;
                let pos = block
                    .pages
                    .iter()
                    .rposition(|p| Arc::ptr_eq(p, page))
                    .or_else(|| {
                        if block.pages.len() >= 63 {
                            return None;
                        }
                        block.pages.push(page.clone());
                        Some(block.pages.len() - 1)
                    });
                if let Some(n) = pos {
                    return Some(((n as u32 + 1) << 24) | start as u32);
                }
            }
        }
        *slot = (((previous.len() + 1) << 14) | self.local.len()) as u32;
        None
    }
}

// Absence of a required letter rules out a match. Collisions only cost a
// comparison. Non-ASCII names always use the Unicode case folding path.
const LETTERS: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let b = i as u8;
        if !b.is_ascii() {
            table[i] = u32::MAX;
        } else if b.is_ascii_alphanumeric() {
            table[i] = 1 << (b & 31);
        }
        i += 1;
    }
    table
};
#[inline]
fn letters(text: &str) -> u32 {
    text.bytes().fold(0, |bits, b| bits | LETTERS[b as usize])
}

impl Block {
    fn modified(&self, i: usize) -> u16 {
        self.days.get(i).or(self.days.first()).copied().unwrap_or(0)
    }
    fn push_day(&mut self, day: u16) {
        if self.days.is_empty() {
            self.days.push(day);
        } else if self.days.len() != 1 || self.days[0] != day {
            self.days.resize(self.rows.len() - 1, self.days[0]);
            self.days.push(day);
        }
    }
    fn compact(&mut self) {
        if let Some(page) = self.pages.first_mut().and_then(Arc::get_mut) {
            page.shrink_to_fit();
        }
        self.pages.shrink_to_fit();
        self.sizes.shrink_to_fit();
        self.days.shrink_to_fit();
        self.dirs.shrink_to_fit();
        self.rows.shrink_to_fit();
        if let Some(extra) = &mut self.extras {
            extra.executables.shrink_to_fit();
            extra.large.shrink_to_fit();
        }
    }
    fn size(&self, i: usize) -> u64 {
        let size = self.sizes[i] as usize;
        if size < INDIRECT {
            size as u64
        } else {
            self.extras.as_ref().expect("large file table").large[size - INDIRECT]
        }
    }
    fn directory(&self, i: usize) -> &Directory {
        &self.dirs[self.dirs.partition_point(|d| d.end as usize <= i)]
    }
    fn push(&mut self, parent: &Arc<Path>, title: &str, kind: Kind, size: u64) {
        if self.pages.is_empty() {
            self.pages.push(Arc::default());
        }
        let page = Arc::make_mut(&mut self.pages[0]);
        let address = page.len() as u32;
        page.push_str(title);
        self.append(parent, title, kind, size, address)
    }
    fn append(&mut self, parent: &Arc<Path>, title: &str, kind: Kind, size: u64, address: u32) {
        debug_assert!(self.rows.len() < BLOCK_SIZE && self.raw_len + title.len() <= MAX_NAMES);
        debug_assert!((1..=1024).contains(&title.len()));
        self.raw_len += title.len();
        self.max_size = self.max_size.max(size);
        if self.dirs.last().is_none_or(|d| {
            !Arc::ptr_eq(&d.path, parent) && d.path.as_os_str() != parent.as_os_str()
        }) {
            self.dirs.push(Directory {
                path: parent.clone(),
                depth: parent.components().count() as u16,
                start: self.rows.len() as u16,
                end: self.rows.len() as u16,
                has_app: false,
                mask: 0,
            });
        }
        let dir = self.dirs.last_mut().unwrap();
        let mask = letters(title);
        dir.mask |= mask;
        dir.end += 1;
        if kind == Kind::App {
            dir.has_app = true;
            self.extras
                .get_or_insert_with(Default::default)
                .executables
                .push(self.rows.len() as u16);
        }
        let size = if size < INDIRECT as u64 {
            size as u16
        } else {
            let table = &mut self.extras.get_or_insert_with(Default::default).large;
            let id = (INDIRECT + table.len()) as u16;
            table.push(size);
            id
        };
        self.sizes.push(size);
        self.rows.push(Row {
            mask,
            name_kind: address | ((title.len() as u32 - 1) << 14) | ((kind as u32) << 30),
        });
    }
    #[inline]
    fn name(&self, i: usize) -> &str {
        let bits = self.rows[i].name_kind as usize;
        let start = bits & MAX_NAMES;
        let len = ((bits >> 14) & 1023) + 1;
        &self.pages[(bits >> 24) & 63][start..start + len]
    }
    fn item(&self, i: usize) -> Arc<Item> {
        let row = &self.rows[i];
        let title = self.name(i);
        Arc::new(Item {
            title: title.into(),
            path: self.directory(i).path.join(title),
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
    pub issues: Vec<Arc<str>>,
    pub elapsed_ms: u128,
    pub restored: bool,
}

impl Index {
    pub fn drive_counts(&self) -> [usize; 26] {
        let mut counts = [0; 26];
        let mut add = |p: &Path, n| {
            let bytes = p.as_os_str().as_encoded_bytes();
            if bytes.get(1) == Some(&b':') && bytes[0].is_ascii_alphabetic() {
                counts[(bytes[0].to_ascii_uppercase() - b'A') as usize] += n;
            }
        };
        for b in &self.blocks {
            for d in &b.dirs {
                add(&d.path, d.range().len());
            }
        }
        for p in self.apps.keys().chain(self.places.keys()) {
            add(p, 1);
        }
        counts
    }
    pub fn issue(&mut self, path: &Path, err: impl std::fmt::Display) {
        self.skipped += 1;
        if self.issues.len() < 16 {
            self.issues
                .push(format!("{}   ·   {err}", path.display()).into());
        }
    }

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
        if title.is_empty() || title.len() > 1024 {
            self.issue(parent, "Unsupported filename length");
            return;
        }
        if let Some(block) = self.blocks.last_mut().and_then(Arc::get_mut)
            && block.rows.len() < BLOCK_SIZE
            && block.raw_len + title.len() <= MAX_NAMES
        {
            block.push(parent, title, kind, size);
        } else {
            self.compact_tail();
            let mut block = Block::default();
            block.push(parent, title, kind, size);
            self.blocks.push(Arc::new(block));
        }
        self.count += 1;
    }

    pub fn replace_apps(&mut self, other: Self) {
        self.count = self.count - self.apps.len() + other.apps.len();
        self.apps = other.apps;
    }
    pub fn remove_directories(&mut self, remove: impl Fn(&Path) -> bool) {
        // Only rebuild mixed blocks. Earlier snapshots may still be serving results.
        self.blocks.retain_mut(|b| {
            let Some(first) = b.dirs.iter().position(|d| remove(&d.path)) else {
                return true;
            };
            let mut kept = Block::default();
            for (n, d) in b.dirs.iter().enumerate() {
                if n == first || (n > first && remove(&d.path)) {
                    self.count -= d.range().len();
                    continue;
                }
                for i in d.range() {
                    let row = &b.rows[i];
                    kept.push(&d.path, b.name(i), row.kind(), b.size(i));
                    kept.push_day(b.modified(i));
                }
            }
            if kept.rows.is_empty() {
                return false;
            }
            kept.compact();
            *b = Arc::new(kept);
            true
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
                if block.name(i) == name && block.directory(i).path.as_ref() == parent {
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

    // No fuzzy scan of indexed files. Only consult the existing small app table
    // for an otherwise empty, unfiltered app query.
    pub fn suggest(&self, q: &Query, hits: &mut Results) {
        if hits.total > 0
            || q.kind.is_some_and(|k| k != Kind::App)
            || q.pattern
            || q.ext.is_some()
            || q.drive.is_some()
            || q.size.is_some()
            || q.since.is_some()
            || q.folder.is_some()
            || !q.negative.is_empty()
            || q.browse.is_some()
        {
            return;
        }
        let a = q.text.strip_suffix(".exe").unwrap_or(&q.text).as_bytes();
        if !(4..=48).contains(&a.len()) || !a.is_ascii() {
            return;
        }
        for app in self.apps.values() {
            if near(a, app.title.as_bytes()) {
                hits.items.push(app.clone());
            }
        }
        hits.items.sort();
        hits.total = hits.items.len();
        hits.suggested = hits.total > 0;
    }

    /// Search one snapshot. Cancellation returns `None`, never partial results.
    /// An empty result is a completed search and may trigger an app suggestion.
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
            if query.excluded(&item.title)
                || !query.in_scope(item.path.parent().unwrap_or(&item.path))
                || query.ext.is_some()
                || query.size.is_some()
                || query.since.is_some()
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
            while best.len() > RANKED_LIMIT {
                best.pop();
            }
        }
        // Only mandatory letters can reject a directory. Non-ASCII rows have
        // all bits set and are still checked by the Unicode matcher.
        let mut required = if query.text.is_ascii() {
            letters(&query.text)
        } else {
            0
        };
        if let Some(ext) = &query.ext {
            required |= ext.split(',').map(letters).fold(u32::MAX, |a, b| a & b);
        }
        // Only letters with no digit collision are proven present by the mask.
        // All other candidates still require a byte comparison.
        let single = match query.text.as_bytes() {
            [c] if c.is_ascii_alphanumeric() && query.negative.is_empty() => {
                let unique = LETTERS[*c as usize] & letters("0123456789") == 0;
                Some((*c, unique))
            }
            _ => None,
        };
        let all_names = query.negative.is_empty()
            && suffix == Some("")
            && query.kind.is_none()
            && query.ext.is_none()
            && query.size.is_none()
            && query.since.is_none();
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
            if cancelled() {
                return None;
            }
            if let Some((op, limit)) = query.size
                && ((op == '>' && block.max_size <= limit) || (op == '=' && block.max_size < limit))
            {
                continue;
            }
            // Whole blocks are already ordered. Reference them directly for "*" and
            // drive/folder listings. Mixed-scope boundary blocks still use the regular filters.
            if all_names && block.dirs.iter().all(|d| query.in_scope(&d.path)) {
                result.groups.push(Matches {
                    start: result.total,
                    block: block.clone(),
                    ids: None,
                });
                result.total += block.rows.len();
                continue;
            }
            let mut ids = Vec::new();
            for directory in &block.dirs {
                if (query.kind == Some(Kind::App) && !directory.has_app)
                    || directory.mask & required != required
                    || !query.in_scope(&directory.path)
                {
                    continue;
                }
                for (offset, row) in block.rows[directory.range()].iter().enumerate() {
                    let i = directory.start as usize + offset;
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
                        && (row.kind() == Kind::Folder || !compare(block.size(i), op, bytes))
                    {
                        continue;
                    }
                    if query.since.is_some_and(|d| block.modified(i) < d) {
                        continue;
                    }
                    let name = block.name(i);
                    if let Some(ext) = &query.ext
                        && (row.kind() == Kind::Folder
                            || !name.rsplit_once('.').is_some_and(|(_, suffix)| {
                                ext.split(',').any(|e| {
                                    !e.is_empty()
                                        && suffix.eq_ignore_ascii_case(e.trim_start_matches('.'))
                                })
                            }))
                    {
                        continue;
                    }
                    let ascii = row.mask != u32::MAX || name.is_ascii();
                    if let Some(suffix) = suffix
                        && (suffix.is_empty() || ascii)
                    {
                        if name
                            .as_bytes()
                            .get(name.len().saturating_sub(suffix.len())..)
                            .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix.as_bytes()))
                            && (query.negative.is_empty() || !query.excluded(name))
                        {
                            result.total += 1;
                            ids.push(i as u16);
                        }
                        continue;
                    }
                    let q = if let Some((c, unique)) = single
                        && ascii
                        && row.kind() != Kind::App
                    {
                        // Once only prefixes or better fit in the top 50, a
                        // non-prefix still contributes to the total, but its
                        // word boundary no longer affects the visible results.
                        let prefixes_only = best.len() == RANKED_LIMIT
                            && best.peek().is_some_and(|r| r.key.0 <= Quality::Prefix);
                        if prefixes_only && !name.as_bytes()[0].eq_ignore_ascii_case(&c) {
                            if unique && row.mask != u32::MAX
                                || name.bytes().any(|b| b.eq_ignore_ascii_case(&c))
                            {
                                result.total += 1;
                            }
                            continue;
                        }
                        let Some(q) = single_quality(name.as_bytes(), c) else {
                            continue;
                        };
                        q
                    } else {
                        if ascii {
                            lower.clear();
                            lower.push_str(name);
                            lower.make_ascii_lowercase();
                        } else {
                            lower = name.to_lowercase();
                        }
                        let Some(q) = query.quality(&lower, row.kind() == Kind::App) else {
                            continue;
                        };
                        if query.negative.iter().any(|n| lower.contains(n)) {
                            continue;
                        }
                        q
                    };
                    result.total += 1;
                    if pattern {
                        ids.push(i as u16);
                        continue;
                    }
                    let (dir, depth) = (directory.path.as_ref(), directory.depth as usize);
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
                    if best.len() < RANKED_LIMIT {
                        best.push(candidate);
                    } else if let Some(mut worst) = best.peek_mut()
                        && candidate < *worst
                    {
                        *worst = candidate;
                    }
                }
            }
            if !ids.is_empty() {
                result.groups.push(Matches {
                    start: result.total - ids.len(),
                    block: block.clone(),
                    ids: Some(ids),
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
    // None means the complete block in its natural order.
    ids: Option<Vec<u16>>,
}

#[derive(Default)]
pub struct Results {
    pub items: Vec<Arc<Item>>,
    pub total: usize,
    groups: Vec<Matches>,
    pub suggested: bool,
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
        self.groups.iter().find_map(|g| {
            for d in &g.block.dirs {
                if d.path.as_ref() != parent {
                    continue;
                }
                if let Some(ids) = &g.ids {
                    let start = ids.partition_point(|&id| id < d.start);
                    if let Some(i) = ids[start..]
                        .iter()
                        .take_while(|&&id| id < d.end)
                        .position(|&n| g.block.name(n as usize) == name)
                    {
                        return Some(g.start + start + i);
                    }
                } else if let Some(i) = d.range().find(|&i| g.block.name(i) == name) {
                    return Some(g.start + i);
                }
            }
            None
        })
    }
    pub fn get(&self, i: usize) -> Option<Arc<Item>> {
        if i < self.items.len() {
            return Some(self.items[i].clone());
        }
        let end = self.groups.partition_point(|g| g.start <= i);
        let group = self.groups.get(end.checked_sub(1)?)?;
        let offset = i - group.start;
        let row = match &group.ids {
            Some(ids) => *ids.get(offset)? as usize,
            None if offset < group.block.rows.len() => offset,
            None => return None,
        };
        Some(group.block.item(row))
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
    since: Option<u16>,
    pub browse: Option<PathBuf>,
    negative: Vec<String>,
    pub ranks: Arc<Vec<(PathBuf, u32)>>,
}

impl Query {
    pub fn parse(input: &str, filter: Option<Kind>) -> Self {
        let text = input.trim().trim_matches('"').trim().to_lowercase();
        let mut drive = None;
        let mut ext = None;
        let mut folder = None;
        let mut size = None;
        let mut after = None;
        let mut words = Vec::new();
        let mut negative = Vec::new();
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
            } else if let Some(days) = word.strip_prefix("modified:").and_then(since) {
                after = Some(days);
            } else if let Some(list) = word.strip_prefix("type:").and_then(category) {
                ext = Some(list.to_owned());
            } else if let Some(s) = word.strip_prefix("size:").and_then(parse_size) {
                size = Some(s);
            } else if let Some(term) = word.strip_prefix('-').filter(|t| !t.is_empty())
                && !input.trim().starts_with('"')
                && (!words.is_empty()
                    || ext.is_some()
                    || drive.is_some()
                    || folder.is_some()
                    || size.is_some()
                    || after.is_some())
            {
                negative.push(term.to_owned());
            } else {
                words.push(word);
            }
        }
        let text = if negative.is_empty()
            && drive.is_none()
            && ext.is_none()
            && size.is_none()
            && after.is_none()
            && folder.is_none()
        {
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
            since: after,
            negative,
            browse: None,
            ranks: Arc::default(),
        }
    }

    fn excluded(&self, name: &str) -> bool {
        self.negative.iter().any(|n| {
            if name.is_ascii() && n.is_ascii() {
                name.as_bytes()
                    .windows(n.len())
                    .any(|w| w.eq_ignore_ascii_case(n.as_bytes()))
            } else {
                name.to_lowercase().contains(n)
            }
        })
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

/// Match one lowercase ASCII letter or digit without allocating a lowercase name.
fn single_quality(name: &[u8], c: u8) -> Option<Quality> {
    if name.first()?.eq_ignore_ascii_case(&c) {
        return Some(if name.len() == 1 {
            Quality::Exact
        } else {
            Quality::Prefix
        });
    }
    let mut found = None;
    for pair in name.windows(2) {
        if pair[1].eq_ignore_ascii_case(&c) {
            if !pair[0].is_ascii_alphanumeric() {
                return Some(Quality::Word);
            }
            found = Some(Quality::Contains);
        }
    }
    found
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

// One insertion, deletion, substitution or swap. No distance matrix or retained index.
fn near(a: &[u8], b: &[u8]) -> bool {
    if a.len().abs_diff(b.len()) > 1 || !b.is_ascii() {
        return false;
    }
    let (a, b) = if a.len() > b.len() { (b, a) } else { (a, b) };
    let i = a
        .iter()
        .zip(b)
        .position(|(x, y)| !x.eq_ignore_ascii_case(y))
        .unwrap_or(a.len());
    if a.len() != b.len() {
        return a[i..].eq_ignore_ascii_case(&b[i + 1..]);
    }
    i < a.len()
        && (a[i + 1..].eq_ignore_ascii_case(&b[i + 1..])
            || (i + 1 < a.len()
                && a[i].eq_ignore_ascii_case(&b[i + 1])
                && a[i + 1].eq_ignore_ascii_case(&b[i])
                && a[i + 2..].eq_ignore_ascii_case(&b[i + 2..])))
}
fn today() -> u16 {
    day(std::time::SystemTime::now())
}
pub(crate) fn day(time: std::time::SystemTime) -> u16 {
    time.duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map_or(0, |d| (d.as_secs() / 86400 + 1).min(65535) as u16)
}
fn since(v: &str) -> Option<u16> {
    let days = match v {
        "today" => 1,
        "week" => 7,
        "month" => 30,
        _ => v.strip_suffix('d')?.parse::<u16>().ok()?,
    };
    (days > 0).then(|| today().saturating_sub(days - 1).max(1))
}
fn category(v: &str) -> Option<&'static str> {
    Some(match v {
        "image" | "images" => "png,jpg,jpeg,gif,webp,bmp,svg,avif,heic,tif,tiff,ico",
        "video" | "videos" => "mp4,webm,mov,avi,mkv,wmv,m4v",
        "audio" | "music" => "mp3,m4a,flac,wav,aac,ogg,opus,wma",
        "docs" | "documents" => "pdf,doc,docx,txt,md,rtf,xls,xlsx,csv,ppt,pptx,odt,ods",
        "archives" | "archive" => "zip,rar,7z,gz,tar,xz,bz2",
        "code" => {
            "rs,py,js,jsx,ts,tsx,cpp,c,h,cs,java,go,rb,html,css,sql,toml,json,yaml,yml,ps1,sh"
        }
        _ => return None,
    })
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
    fn typo_suggestions_never_override_existing_results_or_filters() {
        let ix = index(&[("Notepad", Kind::App)]);
        for (name, expected) in [
            ("notpead", true),
            ("notepad", false),
            ("drive:d notpead", false),
            ("notpead*", false),
        ] {
            let q = Query::parse(name, None);
            let mut r = ix.search(&q);
            ix.suggest(&q, &mut r);
            assert_eq!(r.suggested, expected);
        }
    }
    #[test]
    fn negative_filters_cover_fast_paths_and_unicode() {
        let ix = index(&[
            ("INVOICE.pdf", Kind::File),
            ("notes.pdf", Kind::File),
            ("résumé.pdf", Kind::File),
        ]);
        for (q, count) in [
            ("*.pdf -invoice", 2),
            ("* -invoice -rés", 1),
            ("ext:pdf -NOTES", 2),
            ("pdf -invoice", 2),
        ] {
            assert_eq!(ix.search(&Query::parse(q, None)).len(), count, "{q}");
        }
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
        assert!(hits.groups.iter().all(|g| g.ids.is_none()));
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
        for b in ix.blocks.iter().flat_map(|b| &b.dirs) {
            let (key, _) = catalog.visited.get_key_value(b.path.as_ref()).unwrap();
            assert!(Arc::ptr_eq(&b.path, key));
            shared += key.as_os_str().len();
        }
        println!(
            "{} packed blocks, {:.2} MiB of shared path references",
            ix.blocks.len(),
            shared as f64 / 1048576.
        );
        let before: usize = ix.blocks.iter().map(|b| b.raw_len).sum();
        let after: usize = ix.blocks.iter().map(|b| b.pages[0].len()).sum();
        println!("Filename bytes before {before}, after {after}");
        let bytes = ix
            .blocks
            .iter()
            .map(|b| {
                b.pages[0].capacity()
                    + b.pages.capacity() * size_of::<Arc<String>>()
                    + (b.sizes.capacity() + b.days.capacity()) * 2
                    + b.rows.capacity() * size_of::<Row>()
                    + b.extras.as_ref().map_or(0, |e| {
                        size_of::<Extras>() + e.executables.capacity() * 2 + e.large.capacity() * 8
                    })
                    + b.dirs.capacity() * size_of::<Directory>()
                    + size_of::<Block>()
            })
            .sum::<usize>()
            + catalog
                .visited
                .keys()
                .map(|p| p.as_os_str().len())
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
        Arc::make_mut(&mut q.ranks).push((r"D:\test.exe".into(), 10));
        assert_eq!(ix.search(&q).items[0].path, Path::new(r"D:\test.exe"));
        ix.add_entry(Path::new(r"C:\"), "tes.exe", Kind::App);
        q.text = "tes".into();
        q.compact = "tes".into();
        assert_eq!(ix.search(&q).items[0].title, "tes.exe");
    }

    #[test]
    fn mixed_blocks_keep_snapshots_and_duplicate_names_independent() {
        let mut ix = Index::default();
        let dirs = [
            Path::new(r"C:\first"),
            Path::new(r"D:\middle"),
            Path::new(r"D:\last"),
        ];
        for (i, dir) in dirs.iter().enumerate() {
            ix.add_sized(dir, "same.exe", Kind::App, (i as u64 + 1) << 32);
            ix.add_entry(dir, "notes.txt", Kind::File);
        }
        assert_eq!(ix.blocks.len(), 1);
        let q = Query::parse("*.exe", None);
        let drive = ix.search(&Query::parse("drive:d", None));
        assert_eq!(drive.len(), 4);
        assert_eq!(drive.get(0).unwrap().path, dirs[1].join("same.exe"));
        let snapshot = ix.search(&q);
        ix.remove_directories(|d| d == dirs[1]);
        let hits = ix.search(&q);
        assert_eq!(ix.count, 4);
        assert_eq!(hits.len(), 2);
        for (i, d) in dirs.iter().enumerate() {
            let path = d.join("same.exe");
            assert_eq!(snapshot.get(i).unwrap().path, path);
            assert_eq!(snapshot.position(&path), Some(i));
            assert_eq!(ix.recent_app(&path).is_some(), i != 1);
        }
        assert_eq!(hits.position(&dirs[2].join("same.exe")), Some(1));
        let large = ix.search(&Query::parse("drive:d *.exe size:>9gb", None));
        assert_eq!(large.get(0).unwrap().path, dirs[2].join("same.exe"));
        ix.remove_directories(|_| true);
        assert_eq!(ix.count, 0);
        assert_eq!(hits.get(1).unwrap().path, dirs[2].join("same.exe"));
    }

    #[test]
    fn packed_blocks_split_on_utf8_bytes_and_full_indirect_table() {
        let mut ix = Index::default();
        let dir = Path::new(r"D:\test");
        for i in 0..BLOCK_SIZE {
            ix.add_sized(dir, &format!("{i}"), Kind::File, u64::MAX - i as u64);
        }
        let b = &ix.blocks[0];
        assert_eq!(b.rows.len(), BLOCK_SIZE);
        assert_eq!(*b.sizes.last().unwrap(), u16::MAX);
        assert_eq!(b.size(b.rows.len() - 1), u64::MAX - (BLOCK_SIZE - 1) as u64);
        let title = "\u{96ea}".repeat(250) + ".txt";
        for _ in 0..50 {
            ix.add_entry(dir, &title, Kind::File);
        }
        let hits = ix.search(&Query::parse("*.txt", None));
        assert_eq!(hits.len(), 50);
        assert!(ix.blocks.len() >= 4);
        for i in 0..50 {
            assert_eq!(hits.get(i).unwrap().title, title);
        }
    }

    #[test]
    fn shared_names_survive_source_removal_and_keep_independent_sizes() {
        let mut ix = Index::default();
        let mut pool = Builder::default();
        let src: Arc<Path> = Arc::from(Path::new(r"C:\source"));
        let dst: Arc<Path> = Arc::from(Path::new(r"D:\copy"));
        let title = "日本語 shared.exe";
        for i in 0..2048 {
            pool.add(&mut ix, &src, &format!("seed-{i}"), Kind::File, 0);
        }
        let padding = "z".repeat(1024);
        for _ in 0..48 {
            pool.add(&mut ix, &src, &padding, Kind::File, 1);
        }
        pool.add(&mut ix, &src, title, Kind::App, 99);
        pool.flush(&mut ix);
        let snapshot = ix.clone();
        pool.add(&mut ix, &dst, title, Kind::App, 1 << 35);
        pool.flush(&mut ix);
        let tail = ix.blocks.last().unwrap();
        assert!(tail.pages.len() > 1);
        assert_eq!(tail.name(0), title);
        assert_eq!(ix.search(&Query::parse("*.exe size:>1gb", None)).len(), 1);
        assert_eq!(ix.search(&Query::parse("*.exe size:=99", None)).len(), 1);
        ix.remove_directories(|d| d == src.as_ref());
        drop(snapshot);
        assert_eq!(
            ix.recent_app(&dst.join(title)).unwrap().path,
            dst.join(title)
        );
        ix.add_shared(&dst, "more.txt", Kind::File, 25);
        let found = ix.search(&Query::parse("*", None));
        assert_eq!(found.len(), 2);
        assert_eq!(found.get(0).unwrap().title, title);
    }

    #[test]
    fn pooled_and_unpooled_listings_match_across_many_pages() {
        let mut single = Index::default();
        let mut packed = Index::default();
        let mut builder = Builder::default();
        for i in 0..90 {
            let dir: Arc<Path> = Arc::from(PathBuf::from(format!(r"D:\Games\{i}")));
            for n in 0..96 {
                let name = format!("texture-{:03}-{}.dds", n, if n == 0 { i } else { n });
                let size = (i as u64) << 30 | n as u64;
                builder.add(&mut packed, &dir, &name, Kind::File, size);
                single.add_shared(&dir, &name, Kind::File, size);
            }
            builder.flush(&mut packed);
        }
        let dir: Arc<Path> = Arc::from(Path::new(r"C:\tail"));
        for i in 0..90 {
            let name = format!("texture-000-{i}.dds");
            builder.add(&mut packed, &dir, &name, Kind::File, i);
            single.add_shared(&dir, &name, Kind::File, i);
        }
        builder.flush(&mut packed);
        assert_eq!(packed.blocks.last().unwrap().pages.len(), 64);
        for q in [
            "*",
            "*.dds",
            "texture-03",
            "drive:d size:>16gb",
            "drive:c *.dds",
            "* -texture-001",
        ] {
            let query = Query::parse(q, None);
            let a = single.search(&query);
            let b = packed.search(&query);
            assert_eq!((a.total, a.len()), (b.total, b.len()));
            for i in 0..a.len() {
                assert_eq!(a.get(i), b.get(i));
            }
        }
    }

    #[test]
    fn new_filters_and_one_edit_matching() {
        for a in ["notpad", "noteepad", "notepxd", "notpead"] {
            assert!(near(a.as_bytes(), b"Notepad"));
        }
        assert!(!near(b"ntpad", b"Notepad"));
        let mut b = Builder::default();
        let mut ix = Index::default();
        let dir: Arc<Path> = Arc::from(Path::new(r"D:\test"));
        for (name, d) in [("a.JPG", 0), ("b.png", 6), ("c.png", 7), ("d.pdf", 0)] {
            b.add_dated(&mut ix, &dir, name, Kind::File, 80, today() - d);
        }
        b.flush(&mut ix);
        for (q, n) in [
            ("type:images modified:week", 2),
            ("ext:jpg,pdf modified:today", 2),
            ("modified:7d -png", 2),
            ("type:docs", 1),
        ] {
            assert_eq!(ix.search(&Query::parse(q, None)).len(), n, "{q}");
        }
    }
    #[test]
    fn first_keystroke_matches_full_ranking_and_counts() {
        let mut ix = Index::default();
        let dir = Path::new(r"D:\Samples");
        for c in ('a'..='z').chain('0'..='9') {
            for name in [
                format!("a{c}-{c}"),
                format!("_{c}"),
                format!("a{c}"),
                c.to_string(),
            ] {
                ix.add_entry(dir, &name, Kind::File);
            }
            for i in 0..70 {
                ix.add_entry(
                    dir,
                    &format!("{}{i}.dat", c.to_ascii_uppercase()),
                    Kind::File,
                );
            }
        }
        for name in ["Été", "東京-e", "Kelvin", "empty", "0", "P", "Z"] {
            ix.add_entry(dir, name, Kind::Folder);
        }
        ix.add_entry(dir, "E.exe", Kind::App);
        for c in ('a'..='z').chain('0'..='9') {
            for kind in [None, Some(Kind::Folder)] {
                let fast = ix.search(&Query::parse(&c.to_string(), kind));
                // A negative term forces full matching without excluding any fixture.
                let reference = ix.search(&Query::parse(&format!("{c} -neverpresent"), kind));
                assert_eq!(fast.total, reference.total, "{c}");
                assert_eq!(fast.items, reference.items, "{c}");
            }
        }
    }

    #[test]
    fn extension_prefilter_preserves_mixed_case_unicode_and_exact_suffixes() {
        let ix = index(&[
            ("report.PdF", Kind::File),
            ("資料.pdf", Kind::File),
            ("report.pdf.txt", Kind::File),
            ("folder.pdf", Kind::Folder),
            ("résumé.文", Kind::File),
        ]);
        for (text, count) in [
            ("ext:pdf", 2),
            ("report ext:PDF", 1),
            ("ext:文", 1),
            ("ext:csv", 0),
        ] {
            assert_eq!(ix.search(&Query::parse(text, None)).total, count, "{text}");
        }
    }

    #[test]
    fn compact_sizes_keep_exact_byte_counts() {
        assert_eq!(size_of::<Row>(), 8);
        let mut block = Block::default();
        let dir = Arc::from(Path::new(""));
        let sizes = [
            0,
            1,
            INDIRECT as u64 - 1,
            INDIRECT as u64,
            (1 << 31) - 1,
            1 << 31,
            55,
            1 << 32,
            u64::MAX,
        ];
        for n in sizes {
            block.push(&dir, "file", Kind::File, n);
        }
        for (r, n) in sizes.into_iter().enumerate() {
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
