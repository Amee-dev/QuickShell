# QuickShell

QuickShell is a keyboard launcher for Windows written in Rust. Type `notepad` to open an app, `*.pdf` to find PDFs, or `appdata` to open your AppData folder.

[Download QuickShell for Windows x64](https://github.com/Amee-dev/QuickShell/releases/latest/download/QuickShell.exe) · [Release notes](https://github.com/Amee-dev/QuickShell/releases)

## Getting started

Save `QuickShell.exe` in a writable folder and run it. No installation is required. If you're upgrading from v0.1.0, close QuickShell before replacing the executable.

QuickShell searches local fixed drives by default. Apps and folder shortcuts are available first. File results appear as indexing progresses.

Search by name with or without the `.exe` extension. For example, `power shell` matches `powershell.exe`. If several results share a name, press **Ctrl + Enter** to check the location in File Explorer.

## Shortcuts

| Keys | Action |
| --- | --- |
| Ctrl + Alt + Space | Bring QuickShell forward while it's running |
| ↑ / ↓ and Enter | Select and open a result |
| Tab | Cycle through All, Apps, Files and Folders |
| Ctrl + Enter | Show the result in Explorer |
| Ctrl + O | Search one folder, or switch back to the default locations |
| F5 | Refresh the index after files change |
| F8 | Switch layouts |
| Esc | Stop a command, clear the search or hide the empty launcher |
| Ctrl + Q | Quit QuickShell |

## Layouts

**Legacy** opens with a grid of recent apps. **Classic** keeps the original search bar and list. **Dev** adds a terminal-style prompt and numbered results.

In Dev, type `cmd echo hello` or `ps Get-Date` and press Enter to see the output. Each command runs in a fresh process with your Windows permissions. Review commands before running them. Press **Esc** to stop a running command.

## Background behavior and local data

Closing the window sends QuickShell to the system tray. Right-click the tray icon to turn **Start at sign-in** on or off. Turn it off before moving the executable.

QuickShell stores the file index in memory, releases it after two minutes in the tray and rebuilds it the next time you open the launcher. The default scan skips hidden and system entries, the Windows directory, and folders named `.git`, `node_modules` or `target`. Use **Ctrl + O** to select a folder on a removable drive.

QuickShell saves your layout in `quickshell-theme.txt` and up to ten recent app paths in `quickshell-apps.txt` beside the executable. It doesn't save search terms.

## Build on Windows

Install stable Rust with the x64 MSVC toolchain, Visual Studio C++ Build Tools and a Windows SDK.

```powershell
cargo build --release --locked
cargo test --release --locked
```

The executable is in `target/release/quickshell.exe`.

The search design was inspired by [HyperSearch in RustyFiles](https://github.com/gelenmedya/rustyfiles).
