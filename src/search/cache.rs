//! Local, disposable filename index. Stream records and validate all boundaries
//! before exposing a snapshot. Never restore shortcuts or executable commands.
use super::*;
use crate::catalog::Catalog;
use std::sync::Mutex;
static WRITER: Mutex<()> = Mutex::new(());
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::Component,
    sync::atomic::{AtomicBool, Ordering},
};

const MAGIC: &[u8; 8] = b"QSIX0001";
const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ROWS: usize = 5_000_000;
fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}
fn number<const N: usize>(r: &mut impl Read) -> io::Result<[u8; N]> {
    let mut b = [0; N];
    r.read_exact(&mut b)?;
    Ok(b)
}
fn count(r: &mut impl Read) -> io::Result<usize> {
    Ok(u32::from_le_bytes(number(r)?) as usize)
}
fn put(w: &mut impl Write, s: &str) -> io::Result<()> {
    check(s.len() <= u16::MAX as usize)?;
    w.write_all(&(s.len() as u16).to_le_bytes())?;
    w.write_all(s.as_bytes())
}
fn string(r: &mut impl Read, buf: &mut Vec<u8>) -> io::Result<()> {
    buf.resize(u16::from_le_bytes(number(r)?) as usize, 0);
    r.read_exact(buf)
}
fn text(buf: &[u8]) -> io::Result<&str> {
    std::str::from_utf8(buf).map_err(|_| io::ErrorKind::InvalidData.into())
}
fn key(roots: &[PathBuf], exclusions: &[PathBuf]) -> String {
    let paths = |ps: &[PathBuf]| {
        ps.iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!("{}\0{}", paths(roots), paths(exclusions))
}
fn checksum(bytes: &[u8], mut state: u64) -> u64 {
    for &b in bytes {
        state = (state ^ b as u64).wrapping_mul(1099511628211);
    }
    state
}
struct Checked<T>(T, u64);
impl<T: Write> Write for Checked<T> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let n = self.0.write(b)?;
        self.1 = checksum(&b[..n], self.1);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
impl<T: Read> Read for Checked<T> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(b)?;
        self.1 = checksum(&b[..n], self.1);
        Ok(n)
    }
}
pub fn save(file: &Path, roots: &[PathBuf], c: &Catalog, cancel: &AtomicBool) -> io::Result<()> {
    let _writer = WRITER.lock().unwrap();
    check(!cancel.load(Ordering::Relaxed) && c.index.count <= MAX_ROWS)?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = file.with_extension("partial");
    let mut w = Checked(
        BufWriter::with_capacity(128 * 1024, File::create(&temp)?),
        1,
    );
    w.write_all(MAGIC)?;
    put(&mut w, &key(roots, &c.exclusions))?;
    w.write_all(&(c.visited.len() as u32).to_le_bytes())?;
    for (path, stamp) in &c.visited {
        put(&mut w, &path.to_string_lossy())?;
        w.write_all(&stamp.to_le_bytes())?;
    }
    let listings: usize = c.index.blocks.iter().map(|b| b.dirs.len()).sum();
    w.write_all(&(listings as u32).to_le_bytes())?;
    for b in &c.index.blocks {
        check(!cancel.load(Ordering::Relaxed))?;
        for d in &b.dirs {
            put(&mut w, &d.path.to_string_lossy())?;
            w.write_all(&(d.range().len() as u32).to_le_bytes())?;
            for i in d.range() {
                let row = &b.rows[i];
                put(&mut w, b.name(i))?;
                w.write_all(&[row.kind() as u8])?;
                w.write_all(&b.size(row).to_le_bytes())?;
            }
        }
    }
    w.0.write_all(&w.1.to_le_bytes())?;
    w.flush()?;
    check(w.0.get_ref().metadata()?.len() <= MAX_BYTES && !cancel.load(Ordering::Relaxed))?;
    drop(w);
    fs::rename(temp, file)
}

pub fn load(
    file: &Path,
    roots: &[PathBuf],
    c: &mut Catalog,
    cancel: &AtomicBool,
) -> io::Result<()> {
    let f = File::open(file)?;
    let meta = f.metadata()?;
    check(
        meta.len() <= MAX_BYTES
            && meta
                .modified()?
                .elapsed()
                .is_ok_and(|age| age.as_secs() < 86400),
    )?;
    let mut r = Checked(BufReader::with_capacity(128 * 1024, f), 1);
    let mut buf = Vec::new();
    check(number::<8>(&mut r)? == *MAGIC)?;
    string(&mut r, &mut buf)?;
    check(text(&buf)? == key(roots, &c.exclusions))?;
    let dirs = count(&mut r)?;
    check(dirs <= 500_000)?;
    let mut visited: HashMap<Arc<Path>, u64> = HashMap::with_capacity(dirs);
    for _ in 0..dirs {
        string(&mut r, &mut buf)?;
        let dir = PathBuf::from(text(&buf)?);
        check(
            !buf.contains(&0)
                && roots.iter().any(|root| {
                    dir.strip_prefix(root)
                        .is_ok_and(|p| p.components().all(|c| matches!(c, Component::Normal(_))))
                })
                && !c.exclusions.iter().any(|p| dir.starts_with(p)),
        )?;
        visited.insert(dir.into(), u64::from_le_bytes(number(&mut r)?));
    }
    let mut ix = c.index.clone();
    let blocks = count(&mut r)?;
    check(blocks <= 500_000)?;
    for _ in 0..blocks {
        check(!cancel.load(Ordering::Relaxed))?;
        string(&mut r, &mut buf)?;
        let dir = PathBuf::from(text(&buf)?);
        let (dir, _) = visited
            .get_key_value(dir.as_path())
            .ok_or(io::ErrorKind::InvalidData)?;
        let n = count(&mut r)?;
        check(n <= 32_768 && ix.count + n <= MAX_ROWS)?;
        for _ in 0..n {
            string(&mut r, &mut buf)?;
            let s = text(&buf)?;
            check(
                !s.is_empty()
                    && s.len() <= 1024
                    && !s.contains(['\0', '\\', '/', ':'])
                    && s != "."
                    && s != "..",
            )?;
            let kind = match number::<1>(&mut r)?[0] {
                0 if s
                    .rsplit_once('.')
                    .is_some_and(|(_, e)| e.eq_ignore_ascii_case("exe")) =>
                {
                    Kind::App
                }
                1 => Kind::Folder,
                2 => Kind::File,
                _ => return Err(io::ErrorKind::InvalidData.into()),
            };
            ix.add_shared(dir, s, kind, u64::from_le_bytes(number(&mut r)?));
        }
    }
    check(u64::from_le_bytes(number(&mut r.0)?) == r.1 && r.0.read(&mut [0])? == 0)?;
    ix.compact_tail();
    c.visited = visited;
    c.index = ix;
    Ok(())
}

#[test]
fn cache_round_trip_and_corruption_rejection() {
    let tmp = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("qs-cache-{}.bin", std::process::id()));
    let roots = [PathBuf::from(r"D:\Games")];
    let mut c = Catalog::default();
    let cancel = AtomicBool::new(false);
    c.visited.insert(roots[0].clone().into(), 1);
    c.index.add_sized(&roots[0], "test.exe", Kind::App, 5000);
    let nested = roots[0].join("nested");
    c.visited.insert(nested.clone().into(), 2);
    c.index.add_sized(&nested, "big.bin", Kind::File, 1 << 36);
    save(&tmp, &roots, &c, &cancel).unwrap();
    let mut restored = Catalog::default();
    load(&tmp, &roots, &mut restored, &cancel).unwrap();
    assert_eq!(
        restored
            .index
            .search(&Query::parse("test size:>4kb", None))
            .total,
        1
    );
    let large = restored
        .index
        .search(&Query::parse("*.bin size:>32gb", None));
    assert_eq!(large.get(0).unwrap().path, nested.join("big.bin"));
    let mut bytes = fs::read(&tmp).unwrap();
    let n = bytes.len();
    bytes[n - 10] ^= 1;
    fs::write(&tmp, bytes).unwrap();
    let mut fresh = Catalog::default();
    assert!(load(&tmp, &roots, &mut fresh, &cancel).is_err());
    assert_eq!(fresh.index.count, 0);
    fs::remove_file(tmp).unwrap();
}

#[test]
#[ignore = "Requires a local QuickShell cache"]
fn warmed_snapshot() {
    let roots = crate::windows::default_roots();
    let mut c = Catalog::default();
    let cancel = AtomicBool::new(false);
    let start = std::time::Instant::now();
    load(
        &crate::windows::cache_path().unwrap(),
        &roots,
        &mut c,
        &cancel,
    )
    .unwrap();
    println!(
        "Restored {} entries in {:?}",
        c.index.count,
        start.elapsed()
    );
    let check = std::time::Instant::now();
    let dirty = c.outdated(&cancel);
    println!("{} changed folders in {:?}", dirty.len(), check.elapsed());
    c.refresh(
        dirty,
        &roots,
        &cancel,
        crate::windows::windows_dir().as_deref(),
    );
    if Path::new(r"D:\Games\ELDEN RING\Game\eldenring.exe").is_file() {
        assert_eq!(
            c.index
                .search(&Query::parse("drive:d elden ring.exe", None))
                .items[0]
                .path,
            Path::new(r"D:\Games\ELDEN RING\Game\eldenring.exe")
        );
    }
}
