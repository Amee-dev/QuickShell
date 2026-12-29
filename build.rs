//! Generate the Windows resources with the SDK already used by the MSVC build.
use std::{env, fs, path::PathBuf, process::Command};

fn logo(size: u32) -> Vec<u8> {
    let mut rgba = Vec::new();
    for y in 0..size {
        for x in 0..size {
            // Draw the prompt at 4x coverage for small Explorer icons.
            let mut samples = 0;
            let mut dark = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let a = (4.0 * (4 * x + sx) as f32 + 2.0) / size as f32;
                    let b = (4.0 * (4 * y + sy) as f32 + 2.0) / size as f32;
                    let dx = ((a - 8.).abs() - 4.).max(0.);
                    let dy = ((b - 8.).abs() - 4.).max(0.);
                    if dx * dx + dy * dy > 16. {
                        continue;
                    }
                    samples += 1;
                    let tip = (b - 7.75).abs();
                    if (tip < 4. && (a + tip - 7.75).abs() < 1.3 && a > 3.)
                        || ((8.5..13.).contains(&a) && (10.0..12.).contains(&b))
                    {
                        dark += 1;
                    }
                }
            }
            for (bg, fg) in [(106, 19), (231, 22), (193, 29)] {
                rgba.push(((bg * (samples - dark) + fg * dark) / samples.max(1)) as u8);
            }
            rgba.push((samples * 255 / 16) as u8);
        }
    }
    rgba
}

fn icon() -> Vec<u8> {
    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = Vec::new();
    for size in sizes {
        let offset = (6 + 16 * sizes.len() + images.len()) as u32;
        let mask = size.div_ceil(32) * 4 * size;
        let length = 40 + 4 * size * size + mask;
        ico.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend(length.to_le_bytes());
        ico.extend(offset.to_le_bytes());
        for field in [
            40,
            size,
            size * 2,
            0x00200001,
            0,
            4 * size * size,
            0,
            0,
            0,
            0,
        ] {
            images.extend(field.to_le_bytes());
        }
        for line in logo(size).chunks_exact(4 * size as usize).rev() {
            for p in line.as_chunks::<4>().0 {
                images.extend([p[2], p[1], p[0], p[3]]);
            }
        }
        images.resize(images.len() + mask as usize, 0);
    }
    ico.extend(images);
    ico
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("icon.rgba"), logo(64)).unwrap();
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    fs::write(out.join("QuickShell.ico"), icon()).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let numbers = version.replace('.', ",");
    fs::write(
        out.join("QuickShell.rc"),
        format!(
            r#"
1 ICON "QuickShell.ico"
1 VERSIONINFO
 FILEVERSION {numbers},0
 PRODUCTVERSION {numbers},0
 FILEOS 0x40004
 FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "FileDescription", "QuickShell"
   VALUE "InternalName", "QuickShell"
   VALUE "Comments", "Local search, application launcher and developer tools"
   VALUE "FileVersion", "{version}"
   VALUE "ProductName", "QuickShell"
   VALUE "ProductVersion", "{version}"
   VALUE "OriginalFilename", "QuickShell.exe"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#
        ),
    )
    .unwrap();
    let sdk = env::var_os("WindowsSdkDir")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join(r"Windows Kits\10")
        });
    let rc = fs::read_dir(sdk.join("bin"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path().join(r"x64\rc.exe"))
        .filter(|p| p.is_file())
        .max()
        .unwrap_or_else(|| PathBuf::from("rc.exe"));
    let status = Command::new(rc)
        .current_dir(&out)
        .args(["/nologo", "/fo", "QuickShell.res", "QuickShell.rc"])
        .status()
        .expect("Install the Windows SDK resource compiler");
    assert!(status.success(), "Windows resource compilation failed");
    println!(
        "cargo:rustc-link-arg-bin=quickshell={}",
        out.join("QuickShell.res").display()
    );
}
