//! Portable settings belong to the executable, independent of the working directory.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub fn path(name: &str) -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let base = exe
        .parent()
        .ok_or_else(|| io::Error::other("No application directory"))?;
    resolve(base, name)
}

fn resolve(base: &Path, name: &str) -> io::Result<PathBuf> {
    let dir = base.join("Data");
    let target = dir.join(name);
    let old = base.join(name);
    if target.is_file() {
        return Ok(target);
    }
    if old.is_file() {
        // Support upgrades in place without overwriting an existing profile.
        if fs::create_dir_all(&dir)
            .and_then(|_| fs::rename(&old, &target))
            .is_err()
        {
            return Ok(old);
        }
    } else {
        fs::create_dir_all(dir)?;
    }
    Ok(target)
}

#[test]
fn old_profiles_migrate_once_and_preserve_new_data() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("profile-{}", std::process::id()));
    fs::create_dir_all(&base).unwrap();
    let old = base.join("theme.txt");
    fs::write(&old, "Dev").unwrap();
    let target = resolve(&base, "theme.txt").unwrap();
    assert_eq!(target, base.join("Data/theme.txt"));
    assert_eq!(fs::read_to_string(&target).unwrap(), "Dev");
    assert!(!old.exists());
    fs::write(&old, "Classic").unwrap();
    assert_eq!(resolve(&base, "theme.txt").unwrap(), target);
    assert_eq!(fs::read_to_string(&target).unwrap(), "Dev");
    fs::remove_file(old).unwrap();
    fs::remove_file(target).unwrap();
    fs::remove_dir(base.join("Data")).unwrap();
    fs::remove_dir(base).unwrap();
}
