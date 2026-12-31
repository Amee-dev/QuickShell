# QuickShell

QuickShell is a keyboard launcher for Windows written in Rust. Type `notepad` to open an app, `*.pdf` to find PDFs, or `appdata` to open your AppData folder.

[Download QuickShell for Windows x64](https://github.com/Amee-dev/QuickShell/releases/latest/download/QuickShell.exe) · [Release notes](https://github.com/Amee-dev/QuickShell/releases)

## Getting started

Save `QuickShell.exe` in a writable folder and run it. No installation is required. Press **F1** for the built-in guide. Use the left and right arrow keys to switch topics. Click an example to copy it, then press **Esc** to return to the previous screen.

QuickShell searches local fixed drives by default. Apps and folder shortcuts are available first. QuickShell also checks the Windows Apps folder for packaged apps that have no Start Menu shortcut file. Search by display name in **All** or **Apps** and press **Enter** to launch. Press **F5** after installing a new app. File results appear as indexing progresses.

### Upgrading

Press **Ctrl + Q** to quit QuickShell, then replace `QuickShell.exe` in the same folder. Keep the `Data` folder beside the executable to preserve your settings, layout and recent apps.

If you’re upgrading from v0.3.0, QuickShell moves your preferences and recent apps into `Data` on first use. Existing files in `Data` take precedence.

## Quick actions, pins and aliases

Press **Ctrl + K** and type part of an action name, such as `refresh` or `preview`. Choose an action with the arrow keys and press **Enter**. **Esc** returns to your search.

Right-click a result and choose **Pin to home** to keep it above recent apps. To open a folder by name, choose **Edit alias**, enter a name such as `docs` and press **Ctrl + S**. Type the exact alias in the launcher and press **Enter**. Aliases ignore capitalization and respect the active result filter.

Manage up to 64 saved items in **Settings → Pins & aliases**, including up to 10 pins. Aliases must start with an English letter and can contain up to 32 letters, digits, underscores or hyphens. The names `cmd`, `ps`, `powershell` and `uuid` are reserved.

## Workspaces and saved searches

To reopen a project in one step, press **Ctrl + K**, choose **Create workspace** and give it a name such as `studio`. Add one target per line. A workspace can open up to 16 apps, folders, files, aliases or HTTPS links. Check the first line before saving. QuickShell fills it with the selected result when available.

For a reusable search, type `type:docs modified:7d`, open **Ctrl + K** and choose **Save current search**. Name it `weekly`. Type `weekly` and press **Enter** to run the query against the current index.

Use **Saved shortcuts and global hotkeys** to manage up to 32 named searches, workspaces, actions and alias shortcuts. Record a key combination to use one while QuickShell is running in the tray. Saved searches cannot run shell commands.

## Desktop actions

- Press **Ctrl + J**, type part of a window title and press **Enter** to switch to it.
- Right-click a file or folder to rename it, copy or move it to another folder, or send it to the Recycle Bin. Review the path and confirm the operation.
- Open **Ctrl + K → System controls** for Windows Settings, lock, sleep, restart and shutdown. QuickShell asks for confirmation before locking the PC or changing its power state.

## Calculator and web searches

| Input | Result |
| --- | --- |
| `=sqrt(81)+sin(pi/2)` | 10. Trigonometric functions use radians. |
| `=15%*200` | 30. Use `7%3` for the remainder. |
| `=hex 255` or `=dec FF` | Convert integers between hexadecimal and decimal |
| `32 F to C` or `1 GiB to MiB` | Convert temperature or storage units. Length, mass and time are also supported. |
| `g rust docs`, `gh egui`, `yt rust tutorial` | Search Google, GitHub or YouTube in the default browser |

Press **Enter** to copy a calculation. **Ctrl + K → Calculator history** shows up to 20 copied results from the current session. Web searches open only when you select **Open** or press **Enter**. Quote the full query to search local filenames that start with a web prefix.

## Profiles and portable mode

Use **Ctrl + K → Export settings** to save a `.qsp` profile. It includes your layout, preferences, pins, aliases, saved queries, workspaces and shortcuts. It excludes recent apps, command history and the index. Profiles can contain private paths and URLs. Only import trusted files. Review the targets and key combinations, then save in Settings to apply them.

**Settings → Index & memory → Portable mode** puts the cache in `Data/files-v2.bin` beside the executable. Switching locations leaves the previous cache in place. Upgrading from v0.5.2 rebuilds the index once to include modification dates. The old `files-v1.bin` is no longer used.

In **Appearance**, choose whether the launcher follows the pointer or the active window. **Diagnostics** reports the process working set, last search time and cache size.

## Search

| Query | Result |
| --- | --- |
| `notepad` | Find an app by name |
| `*` | List all indexed entries in the current search scope |
| `in:reports` | List entries whose parent folder path contains “reports” |
| `*.pdf` | List indexed PDFs |
| `*.pdf -invoice -draft` | Exclude PDFs with “invoice” or “draft” in the filename |
| `in:reports *.pdf` | Find PDFs with “reports” anywhere in the parent folder path |
| `size:>1gb` | Find indexed files larger than 1 GiB across the current search scope |
| `drive:d ext:pdf size:>1mb` | Find PDFs larger than 1 MiB on drive D |
| `report ext:csv` | Find CSV files with “report” in the name |
| `appdata` | Open your AppData folder |
| `=(12+8)/4` | Calculate the result and press Enter to copy it |

Use `in:` with a case-insensitive path fragment. For example, `in:reports/2026` matches files under `Reports\2026` and its subfolders. Both slash styles work. The filter stops at the first space, so use a distinctive part of a folder name such as `in:projects` for `Client Projects`.

Use `ext:pdf,docx` for multiple extensions or a category such as `type:images`, `type:video`, `type:audio`, `type:docs`, `type:code` or `type:archives`. The last `ext:` or `type:` wins. Add `modified:today`, `modified:7d`, `modified:week` or `modified:month` to filter by UTC date. Week and month cover the last 7 and 30 days including today.

Combine `in:`, `drive:`, `ext:` and `size:` in any order. Size comparisons accept `<`, `>` and `=`. Units use powers of 1024.

If a search finds no matches, QuickShell can suggest an installed app for one missing, extra, substituted or transposed character, such as `notpead` for Notepad.

Press **F3** to see file details and preview up to 12 KiB of supported text or source files. PDFs and images show details only. Select **Copy path** in the preview to copy the full path. Right-click a result to copy its path or reveal it in Explorer. Executables also offer **Run as administrator**.

For packaged Windows apps, **Copy path** copies the Windows shell address. **Ctrl + Enter** shows the app in the Windows Apps folder. Terminal and administrator actions are available only for supported filesystem results.

### Browse a folder

Type a local path with a trailing backslash, such as `%USERPROFILE%\`, to list its immediate contents. You can also right-click a folder and select **Browse folder**. **Alt + Right** enters the selected folder, **Alt + Left** goes up one level and **Enter** opens the selection in Windows.

Right-click a file or folder and choose **Open CMD here** or **Open PowerShell here** to start a separate terminal in that folder or the file’s parent directory. Disabling commands hides both actions.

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
| Ctrl + K | Open Quick actions |
| Ctrl + J | Switch windows |
| Alt + Right / Alt + Left | Enter a folder or go up one level |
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

Press **Ctrl + ,** to open Settings. Select a section in the sidebar or use the left and right arrow keys. Press **Ctrl + S** to save or **Esc** to leave without saving. Select **Undo changes** to revert edits without closing Settings. Where available, **Reset section** restores defaults for that section only. Save to apply the reset.

- **Search** lets you choose drives, exclude folders and use local launch counts to rank equally relevant apps. Turn off **Hide QuickShell after opening a result** to keep the launcher open.
- **Index & memory** controls live file updates, local caching and when QuickShell releases the index after you hide the launcher. Choose immediately, 30 seconds, 2 minutes or 10 minutes.
- **Appearance** lets you choose a layout, customize colors and glass effects, enable compact rows and adjust the interface scale from 90% to 125%.
- **Shortcuts** lets you record a global shortcut. Combine Ctrl or Alt with a letter, digit, Space or F1 through F11. You can include Shift.
- **Commands** lets you disable CMD and PowerShell or turn off command history. **Clear history now** takes effect immediately, even if you leave without saving.
- **Pins & aliases** lets you edit saved names and choose which items appear on the home screen.
- **Diagnostics** shows scan duration, entry counts by drive and up to 16 skipped paths from the current session. Press **F5** in the launcher for a fresh scan.

Press **F1** to open Help from Settings. Press **Esc** to return to your edits.

### Glass and colors

Open **Settings → Appearance** and select a layout. Press **Ctrl + S** to save or **Esc** to discard edits.

**Glass** is off by default. Select Classic or Legacy and open **Layout & accent** to enable it for that layout. You can also toggle **Glass** from the layout menu. Settings uses the selected finish. Dev stays opaque.

The following controls appear only when glass is enabled for the selected layout. Classic and Legacy share these values.

| Control | Default | Effect |
| --- | --- | --- |
| Opacity | 68% | Lower values reveal more of the desktop. The range is 5% to 98%. |
| Blur | On | Uses Windows acrylic where available. Windows sets the blur radius. |
| Fog | 0% | Adds a soft tint to reduce background contrast. The range is 0% to 100%. |

If acrylic is unavailable or Windows transparency is disabled, you may see a tinted background without live blur.

**Colors** saves a separate palette for each layout. Choose Ocean, Pine, Plum or Ember, or use the picker or a six-digit hex value such as `#62C7AD`. You can change **Background**, **UI icons**, **Text** and **Selection** independently. QuickShell adjusts very bright backgrounds and dark foreground colors for readability.

**UI icons** affects the Q logo, search magnifier and launcher symbols, including the Dev prompt. App, file and tray icons stay unchanged. **Default** clears the selected color override. **Reset colors** restores the current layout’s palette. **Reset section** resets appearance settings across all layouts.

## Layouts and commands

Press **F8** to switch layouts. Legacy shows recent apps in a grid until you pin an item, then switches to a list. Classic uses a compact list. Dev uses a terminal-style prompt and numbered results.

In any layout, type `cmd echo hello` or `ps Get-Date` and press **Enter** or select **Run**. Output appears in the launcher. Each command runs in a separate process with your Windows permissions. Review the full command before running it. Press **Esc** to stop it. Hiding QuickShell leaves the command running.

To search for a filename that starts with `cmd`, `ps` or `powershell` followed by a space, quote the full name, for example `"cmd notes.txt"`.

To recall a command, type `cmd` or `ps` followed by a space, then use the up and down arrow keys. History is shared across shells, so check the prefix before pressing **Enter**. QuickShell keeps up to 30 commands in memory until you quit. Arguments may contain sensitive information. Manage history in **Settings → Commands**.

Dev also supports `hex 255`, `dec FF`, `uuid` and `unix now`. The calculator works in all three layouts.

## Indexing and local data

Closing the window sends QuickShell to the system tray. Right-click the tray icon to enable **Start at sign-in**. Disable it before moving the executable.

By default, QuickShell watches for file changes while the index is in memory. It releases the index after 30 seconds in the tray. You can change that interval in **Settings → Index & memory**. Press **F5** to refresh after connecting a drive or if results appear outdated.

QuickShell can store identical filenames once in memory while keeping each file’s path and size separate. If two folders contain a file named `report.pdf`, both files remain searchable. Use `in:` to narrow results by folder or `size:` to distinguish them by size.

QuickShell can show cached results while it checks folders for changes. It reuses the default index only when the cache is less than 24 hours old. Custom folders selected with **Ctrl + O** are excluded from the cache.

| Location | Contents |
| --- | --- |
| `Data/quickshell-settings.txt` | Preferences, pins, aliases, workspaces and saved shortcuts |
| `Data/quickshell-settings.bak` | Backup used to recover missing or damaged settings |
| `Data/quickshell-theme.txt` | Selected layout |
| `Data/quickshell-apps.txt` | Recent app paths and launch counts |
| `%LOCALAPPDATA%\QuickShell\files-v2.bin` | Default index with names, paths, sizes and dates |

Right-click a recent app and select **Forget this app** to remove its history and launch count. Clearing recent apps resets launch counts and keeps your pins and aliases.

QuickShell saves only the searches you explicitly name. The index contains no file contents or command history. To remove it, disable caching in **Settings → Index & memory** and select **Save**.

## Build on Windows

Install stable Rust with the x64 MSVC toolchain, Visual Studio C++ Build Tools and a Windows SDK.

```powershell
cargo build --release --locked
cargo test --release --locked
```

The executable is in `target/release/quickshell.exe`.

See the [developer guide](DEVELOPMENT.md) for the search architecture, cache format and Windows integration checks.

The search design was inspired by [HyperSearch in RustyFiles](https://github.com/gelenmedya/rustyfiles).
