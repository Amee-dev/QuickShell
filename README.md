# QuickShell

QuickShell is a keyboard launcher for Windows written in Rust. Type `notepad` to open an app, `*.pdf` to find PDFs, or `appdata` to open your AppData folder.

[Download QuickShell for Windows x64](https://github.com/Amee-dev/QuickShell/releases/latest/download/QuickShell.exe) · [Release notes](https://github.com/Amee-dev/QuickShell/releases)

## Getting started

Save `QuickShell.exe` in a writable folder and run it. No installation is required. To upgrade from v0.2.0, press **Ctrl + Q** to quit, then replace the executable in the same folder. Your layout and recent apps carry over.

QuickShell searches local fixed drives by default. Apps and folder shortcuts are available first. File results appear as indexing progresses.

## Search

| Query | Result |
| --- | --- |
| `notepad` | Find an app by name |
| `*.pdf` | List indexed PDFs |
| `drive:d ext:pdf size:>1mb` | Find PDFs larger than 1 MiB on drive D |
| `report ext:csv` | Find CSV files with “report” in the name |
| `appdata` | Open your AppData folder |
| `=(12+8)/4` | Calculate the result and press Enter to copy it |

Combine `drive:`, `ext:` and `size:` in any order. Size comparisons accept `<`, `>` and `=`. Units use powers of 1024.

Press **F3** to see file details and preview up to 12 KiB of supported text or source files. PDFs and images show details only. Right-click a result to copy its path or reveal it in Explorer. Executables also offer **Run as administrator**.

## Shortcuts

| Keys | Action |
| --- | --- |
| Ctrl + Alt + Space | Show QuickShell while it is running (default) |
| ↑ / ↓ and Enter | Select and open a result |
| Tab | Cycle through All, Apps, Files and Folders |
| Ctrl + Enter | Show the result in Explorer |
| Ctrl + O | Search one folder or restore the default locations |
| Ctrl + , | Open Settings |
| F3 | Preview the selected file |
| F5 | Refresh the index after files change |
| F8 | Switch layouts |
| Esc | Stop a command, clear the search or hide the empty launcher |
| Ctrl + Q | Quit QuickShell |

## Settings

Press **Ctrl + ,** to open Settings. Select **Save** to apply changes.

- **Search** lets you choose drives, exclude folders, control live updates and caching, and use local launch counts to rank equally relevant apps.
- **Appearance** lets you switch between Classic, Legacy and Dev, choose an accent color and scale the interface from 90% to 125%.
- **Shortcuts** lets you change the global shortcut and manage Dev command history.

## Layouts and Dev commands

Press **F8** to switch layouts. Legacy shows recent apps in a grid. Classic uses a compact list. Dev adds a command prompt and numbered results.

In Dev, type `cmd echo hello` or `ps Get-Date` and press Enter. Each command runs in a separate process with your Windows permissions. Review commands before running them. Press **Esc** to stop a running command.

To recall a command, type `cmd` or `ps` followed by a space, then use the arrow keys. QuickShell keeps up to 30 commands in memory until you quit. Arguments may contain sensitive information. You can clear or disable history in **Settings → Shortcuts**.

Dev also supports `hex 255`, `dec FF`, `uuid` and `unix now`. The calculator works in all three layouts.

## Indexing and local data

Closing the window sends QuickShell to the system tray. Right-click the tray icon to enable **Start at sign-in**. Disable it before moving the executable.

By default, QuickShell watches for file changes while the index is in memory. It releases the index after 30 seconds in the tray. You can change that interval in **Settings → Search**. Press **F5** to refresh after connecting a drive or if results appear outdated.

QuickShell saves the default index locally and reuses it only when it is less than 24 hours old. It can display cached results while it checks folders for changes. Custom folders selected with **Ctrl + O** are excluded from the cache.

| Location | Contents |
| --- | --- |
| `quickshell-settings.txt` | Search, appearance and shortcut preferences |
| `quickshell-theme.txt` | Selected layout |
| `quickshell-apps.txt` | Recent app paths and launch counts |
| `%LOCALAPPDATA%\QuickShell\files-v1.bin` | File names, paths, sizes and directory timestamps |

The three text files are stored beside the executable. QuickShell does not save search terms. The index contains no file contents or command history. To remove it, disable caching in **Settings → Search** and select **Save**.

## Build on Windows

Install stable Rust with the x64 MSVC toolchain, Visual Studio C++ Build Tools and a Windows SDK.

```powershell
cargo build --release --locked
cargo test --release --locked
```

The executable is in `target/release/quickshell.exe`.

The search design was inspired by [HyperSearch in RustyFiles](https://github.com/gelenmedya/rustyfiles).
