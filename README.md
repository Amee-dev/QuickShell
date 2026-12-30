# QuickShell

QuickShell is a keyboard launcher for Windows written in Rust. Type `notepad` to open an app, `*.pdf` to find PDFs, or `appdata` to open your AppData folder.

[Download QuickShell for Windows x64](https://github.com/Amee-dev/QuickShell/releases/latest/download/QuickShell.exe) · [Release notes](https://github.com/Amee-dev/QuickShell/releases)

## Getting started

Save `QuickShell.exe` in a writable folder and run it. No installation is required. Press **F1** for the built-in guide. Use the left and right arrow keys to switch topics. Click an example to copy it, then press **Esc** to return to the previous screen.

QuickShell searches local fixed drives by default. Apps and folder shortcuts are available first. File results appear as indexing progresses.

### Upgrading

Press **Ctrl + Q** to quit QuickShell, then replace `QuickShell.exe` in the same folder. Keep the `Data` folder beside the executable to preserve your settings, layout and recent apps.

If you’re upgrading from v0.3.0, QuickShell moves your preferences and recent apps into `Data` on first use. Existing files in `Data` take precedence.

## Search

| Query | Result |
| --- | --- |
| `notepad` | Find an app by name |
| `*` | List all indexed entries in the current search scope |
| `in:reports` | List entries whose parent folder path contains “reports” |
| `*.pdf` | List indexed PDFs |
| `in:reports *.pdf` | Find PDFs with “reports” anywhere in the parent folder path |
| `drive:d ext:pdf size:>1mb` | Find PDFs larger than 1 MiB on drive D |
| `report ext:csv` | Find CSV files with “report” in the name |
| `appdata` | Open your AppData folder |
| `=(12+8)/4` | Calculate the result and press Enter to copy it |

Use `in:` with a case-insensitive path fragment. For example, `in:reports/2026` matches files under `Reports\2026` and its subfolders. Both slash styles work. The filter stops at the first space, so use a distinctive part of a folder name such as `in:projects` for `Client Projects`.

Combine `in:`, `drive:`, `ext:` and `size:` in any order. Size comparisons accept `<`, `>` and `=`. Units use powers of 1024.

Press **F3** to see file details and preview up to 12 KiB of supported text or source files. PDFs and images show details only. Select **Copy path** in the preview to copy the full path. Right-click a result to copy its path or reveal it in Explorer. Executables also offer **Run as administrator**.

## Shortcuts

| Keys | Action |
| --- | --- |
| Ctrl + Alt + Space | Show QuickShell while it is running (default) |
| ↑ / ↓ and Enter | Select and open a result |
| Tab / Shift + Tab | Cycle forward or backward through All, Apps, Files and Folders |
| Page Up / Page Down | Move through results one page at a time |
| Ctrl + Shift + P | Copy the selected path |
| Ctrl + Enter | Show the result in Explorer |
| Ctrl + O | Search one folder or restore the default locations |
| Ctrl + , | Open Settings |
| Ctrl + S | Save changes in Settings |
| ← / → | Switch sections in Settings or topics in Help |
| F1 | Open or close Help |
| F3 | Preview the selected file |
| F5 | Refresh the index after files change |
| F8 | Switch layouts |
| Esc | Stop a command, clear the search or hide the empty launcher |
| Ctrl + Q | Quit QuickShell |

## Settings

Press **Ctrl + ,** to open Settings. Select a section in the sidebar or use the left and right arrow keys. Press **Ctrl + S** to save or **Esc** to leave without saving. Select **Undo changes** to revert edits without closing Settings.

- **Search** lets you choose drives, exclude folders and use local launch counts to rank equally relevant apps. Turn off **Hide QuickShell after opening a result** to keep the launcher open.
- **Index & memory** controls live file updates, local caching and when QuickShell releases the index after you hide the launcher. Choose immediately, 30 seconds, 2 minutes or 10 minutes.
- **Appearance** lets you preview a layout and accent color and set the interface scale to 90%, 100%, 110% or 125%.
- **Shortcuts** lets you change the global shortcut and review common keyboard controls.
- **Commands** lets you disable CMD and PowerShell or turn off command history. **Clear history now** takes effect immediately, even if you leave without saving.

Press **F1** to open Help from Settings. Press **Esc** to return to your edits.

## Layouts and commands

Press **F8** to switch layouts. Legacy shows recent apps in a grid. Classic uses a compact list. Dev uses a terminal-style prompt and numbered results.

In any layout, type `cmd echo hello` or `ps Get-Date` and press **Enter** or select **Run**. Output appears in the launcher. Each command runs in a separate process with your Windows permissions. Review the full command before running it. Press **Esc** to stop it. Hiding QuickShell leaves the command running.

To search for a filename that starts with `cmd`, `ps` or `powershell` followed by a space, quote the full name, for example `"cmd notes.txt"`.

To recall a command, type `cmd` or `ps` followed by a space, then use the up and down arrow keys. History is shared across shells, so check the prefix before pressing **Enter**. QuickShell keeps up to 30 commands in memory until you quit. Arguments may contain sensitive information. Manage history in **Settings → Commands**.

Dev also supports `hex 255`, `dec FF`, `uuid` and `unix now`. The calculator works in all three layouts.

## Indexing and local data

Closing the window sends QuickShell to the system tray. Right-click the tray icon to enable **Start at sign-in**. Disable it before moving the executable.

By default, QuickShell watches for file changes while the index is in memory. It releases the index after 30 seconds in the tray. You can change that interval in **Settings → Index & memory**. Press **F5** to refresh after connecting a drive or if results appear outdated.

QuickShell can show cached results while it checks folders for changes. It reuses the default index only when the cache is less than 24 hours old. Custom folders selected with **Ctrl + O** are excluded from the cache.

| Location | Contents |
| --- | --- |
| `Data/quickshell-settings.txt` | Search, appearance, shortcut and command preferences |
| `Data/quickshell-theme.txt` | Selected layout |
| `Data/quickshell-apps.txt` | Recent app paths and launch counts |
| `%LOCALAPPDATA%\QuickShell\files-v1.bin` | File names, paths, sizes and directory timestamps |

Right-click a recent app and select **Forget this app** to remove its history and launch count. **Clear all** resets the entire list and all launch counts.

QuickShell does not save search terms. The index contains no file contents or command history. To remove it, disable caching in **Settings → Index & memory** and select **Save**.

## Build on Windows

Install stable Rust with the x64 MSVC toolchain, Visual Studio C++ Build Tools and a Windows SDK.

```powershell
cargo build --release --locked
cargo test --release --locked
```

The executable is in `target/release/quickshell.exe`.

The search design was inspired by [HyperSearch in RustyFiles](https://github.com/gelenmedya/rustyfiles).
