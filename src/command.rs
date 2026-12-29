//! One command at a time. Only an explicit Run or Enter action starts a process.
use crate::engine::Wake;
use std::{
    io::{self, Read},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Globalization::{GetOEMCP, MultiByteToWideChar},
    System::{JobObjects::*, Pipes::PeekNamedPipe, Threading::CREATE_NO_WINDOW},
};

const LIMIT: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    Cmd,
    PowerShell,
}

pub fn parse(input: &str) -> Option<(Shell, &str)> {
    let (word, body) = input.trim_start().split_once(char::is_whitespace)?;
    let shell = match word.to_ascii_lowercase().as_str() {
        "cmd" => Shell::Cmd,
        "ps" | "powershell" => Shell::PowerShell,
        _ => return None,
    };
    Some((shell, body.trim_start()))
}

impl Shell {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cmd => "CMD",
            Self::PowerShell => "PS",
        }
    }

    fn process(self, body: &str, dir: &Path) -> io::Result<Command> {
        if body.trim().is_empty()
            || body.contains(['\0', '\r', '\n'])
            || body.encode_utf16().count() > 7800
        {
            return Err(io::Error::other(
                "Enter one complete command, up to 7,800 characters.",
            ));
        }
        let system = crate::windows::system_dir()?;
        let mut cmd = match self {
            Self::Cmd => {
                let mut cmd = Command::new(system.join("cmd.exe"));
                // /S removes exactly the outer pair. Leave quotes inside the user's command intact.
                cmd.args(["/D", "/S", "/C"]).raw_arg(format!("\"{body}\""));
                cmd
            }
            Self::PowerShell => {
                let mut ps = Command::new(system.join(r"WindowsPowerShell\v1.0\powershell.exe"));
                ps.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
                    .arg(format!(
                        "[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); {body}"
                    ));
                ps
            }
        };
        cmd.current_dir(dir)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null());
        Ok(cmd)
    }
}

fn decode(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.replace("\r\n", "\n");
    }
    // Older console utilities often write the system OEM code page to a pipe.
    let mut wide = vec![0u16; bytes.len()];
    let len = unsafe {
        MultiByteToWideChar(
            GetOEMCP(),
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            wide.as_mut_ptr(),
            wide.len() as i32,
        )
    };
    if len <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    String::from_utf16_lossy(&wide[..len as usize]).replace("\r\n", "\n")
}

#[derive(Debug, PartialEq)]
enum Event {
    Data(Vec<u8>),
    Limit,
    Done(String),
}

struct Process {
    child: Child,
    job: Option<OwnedHandle>,
}
impl Process {
    fn new(child: Child) -> Self {
        // A private Windows job lets Stop terminate a pipeline, including child utilities.
        let job = unsafe {
            let handle = CreateJobObjectW(null(), null());
            if handle.is_null() {
                None
            } else {
                let job = OwnedHandle::from_raw_handle(handle);
                (AssignProcessToJobObject(handle, child.as_raw_handle()) != 0).then_some(job)
            }
        };
        Self { child, job }
    }
    fn stop(&mut self) {
        if let Some(job) = &self.job {
            unsafe {
                TerminateJobObject(job.as_raw_handle(), 1);
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn run(
    shell: Shell,
    body: &str,
    dir: &Path,
    cancel: &AtomicBool,
    mut send: impl FnMut(Event),
) -> io::Result<String> {
    let (mut reader, writer) = io::pipe()?;
    let child = shell
        .process(body, dir)?
        .stdout(writer.try_clone()?)
        .stderr(writer)
        .spawn()?;
    let mut process = Process::new(child);
    let mut sent = 0;
    let mut buf = [0; 8192];
    let mut exit = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            process.stop();
            return Ok("Stopped".into());
        }
        let mut ready = 0u32;
        // This worker is the pipe's sole reader. Never block on a command waiting for input.
        unsafe {
            PeekNamedPipe(
                reader.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                &mut ready,
                null_mut(),
            );
        }
        if ready > 0 {
            let size = buf.len().min(ready as usize);
            let n = match reader.read(&mut buf[..size]) {
                Ok(n) => n,
                Err(e) => {
                    process.stop();
                    return Err(e);
                }
            };
            if sent < LIMIT {
                send(Event::Data(buf[..n.min(LIMIT - sent)].to_vec()));
            }
            if sent <= LIMIT && sent + n > LIMIT {
                send(Event::Limit);
            }
            sent = sent.saturating_add(n);
        } else if let Some(status) = exit {
            return Ok(status);
        } else {
            match process.child.try_wait() {
                Ok(Some(status)) => exit = Some(format!("Exit {}", status.code().unwrap_or(-1))),
                Ok(None) => thread::sleep(Duration::from_millis(25)),
                Err(e) => {
                    process.stop();
                    return Err(e);
                }
            }
        }
    }
}

#[derive(Default)]
pub struct Console {
    pub text: String,
    pub lines: Vec<std::ops::Range<usize>>,
    pub status: String,
    pub truncated: bool,
    bytes: Vec<u8>,
    rx: Option<mpsc::Receiver<Event>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Console {
    pub fn running(&self) -> bool {
        self.rx.is_some()
    }
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    pub fn clear(&mut self) {
        if !self.running() {
            self.text = String::new();
            self.lines = Vec::new();
            self.status.clear();
            self.bytes = Vec::new();
            self.truncated = false;
        }
    }
    pub fn start(&mut self, ctx: Wake, shell: Shell, body: String, scope: Option<PathBuf>) {
        if self.running() {
            return;
        }
        self.clear();
        self.status = "Running".into();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.stop = Arc::default();
        let stop = self.stop.clone();
        self.worker = Some(thread::spawn(move || {
            let send = |e| {
                let _ = tx.send(e);
                ctx.request_repaint();
            };
            let result = scope
                .map(Ok)
                .unwrap_or_else(crate::windows::profile_dir)
                .and_then(|dir| run(shell, &body, &dir, &stop, &send));
            send(Event::Done(
                result.unwrap_or_else(|e| format!("Error: {e}")),
            ));
        }));
    }
    pub fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        let before = self.bytes.len();
        let mut done = false;
        for event in rx.try_iter() {
            match event {
                Event::Data(chunk) => self.bytes.extend(chunk),
                Event::Limit => self.truncated = true,
                Event::Done(status) => {
                    self.status = status;
                    done = true;
                }
            }
        }
        if done {
            self.rx = None;
        }
        if before != self.bytes.len() {
            self.text = decode(&self.bytes);
            self.lines = visible_lines(&self.text);
        }
        if done {
            self.bytes = Vec::new();
        }
    }
}

// Keep normal output selectable as one label. Large output uses virtual rows
// so a short viewport never needs to lay out a quarter-million glyphs.
fn visible_lines(text: &str) -> Vec<std::ops::Range<usize>> {
    if text.len() <= 16384 {
        return Vec::new();
    }
    let mut rows = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        let end = start + line.len();
        while end - start > 2048 {
            let cut = text.floor_char_boundary(start + 2048);
            rows.push(start..cut);
            start = cut;
        }
        rows.push(start..end);
        start = end + 1;
    }
    rows
}
#[test]
fn large_output_has_bounded_utf8_rows() {
    let line = "€".repeat(8000);
    let text = format!("{line}\n\nend");
    let rows = visible_lines(&text);
    assert!(
        rows.iter()
            .all(|r| text.get(r.clone()).is_some() && r.len() <= 2048)
    );
    assert_eq!(&text[rows.last().unwrap().clone()], "end");
    assert_eq!(
        rows.iter().map(|r| &text[r.clone()]).collect::<String>(),
        line + "end"
    );
}

impl Drop for Console {
    fn drop(&mut self) {
        self.stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn check(shell: Shell, cmd: &str) -> (String, String) {
        let mut data = Vec::new();
        let status = run(
            shell,
            cmd,
            Path::new(env!("CARGO_MANIFEST_DIR")),
            &AtomicBool::new(false),
            |e| {
                if let Event::Data(bytes) = e {
                    data.extend(bytes);
                }
            },
        )
        .unwrap();
        (status, decode(&data))
    }
    #[test]
    fn prefixes_require_a_separate_word() {
        assert_eq!(parse("CMD ipconfig"), Some((Shell::Cmd, "ipconfig")));
        assert_eq!(
            parse("ps   Get-Date"),
            Some((Shell::PowerShell, "Get-Date"))
        );
        assert_eq!(
            parse("PowerShell Get-Location"),
            Some((Shell::PowerShell, "Get-Location"))
        );
        for name in [
            "cmd",
            "cmd.exe",
            "ps",
            "psd file",
            "notepad",
            "powershell.exe",
        ] {
            assert_eq!(parse(name), None);
        }
    }
    #[test]
    fn cmd_quotes_pipes_stderr_and_exit() {
        let (s, text) = check(
            Shell::Cmd,
            r#"echo "abc def" | findstr abc & echo ERRORLINE 1>&2 & exit /b 7"#,
        );
        assert_eq!(s, "Exit 7");
        assert!(
            text.contains("abc def") && text.contains("ERRORLINE"),
            "{text}"
        );
    }
    #[test]
    fn powershell_quotes_unicode_and_pipeline() {
        let (s, text) = check(
            Shell::PowerShell,
            r#""Hello Ω" | ForEach-Object { $_.ToUpper() }"#,
        );
        assert_eq!(s, "Exit 0", "{text}");
        assert_eq!(text.trim(), "HELLO Ω");
    }
    #[test]
    fn ipconfig_returns_output() {
        let (s, text) = check(Shell::Cmd, "ipconfig");
        assert_eq!(s, "Exit 0");
        assert!(!text.trim().is_empty());
    }
    #[test]
    fn cancellation_and_bounded_output() {
        let mut count = 0;
        let mut limited = false;
        let result = run(
            Shell::Cmd,
            "for /l %i in (1,1,12000) do @echo 123456789012345678901234567890",
            Path::new("."),
            &AtomicBool::new(false),
            |event| match event {
                Event::Data(bytes) => count += bytes.len(),
                Event::Limit => limited = true,
                _ => {}
            },
        )
        .unwrap();
        assert_eq!(result, "Exit 0");
        assert_eq!(count, LIMIT);
        assert!(limited);
        let stop = AtomicBool::new(false);
        let result = run(
            Shell::Cmd,
            "echo start & for /l %i in (1,1,100000) do @echo test",
            Path::new("."),
            &stop,
            |_| stop.store(true, Ordering::Relaxed),
        )
        .unwrap();
        assert_eq!(result, "Stopped");
    }
}
