# QuickShell developer guide

QuickShell is a Windows launcher written in Rust. One process owns the tray icon and global shortcut. The launcher can hide, release its renderer and later reopen without starting another process.

## Where to make a change

| Task | Start here | Check next |
| --- | --- | --- |
| Change matching or ranking | [search.rs](src/search.rs) | Query parsing, result counts and the tests at the end of the module |
| Change what gets indexed | [catalog.rs](src/catalog.rs) | [Cache validation](src/search/cache.rs) and [live updates](src/watch.rs) |
| Add a Windows app source | [windows.rs](src/windows.rs) | [Packaged apps](src/windows/apps.rs), [icons](src/icons.rs) and [history](src/history.rs) |
| Add a launcher action | [Quick actions](src/ui/palette.rs) | [Keyboard handling](src/ui.rs), [context menus](src/ui/extras.rs) and [Help](src/ui/help.rs) |
| Add a preference | [settings.rs](src/settings.rs) | Defaults, validation, persistence, section reset and round-trip tests |
| Change appearance | [theme.rs](src/ui/theme.rs) | [Windows painting](src/native/paint.rs) and each layout |
| Change background behavior | [main.rs](src/main.rs) | [Tray](src/tray.rs), [desktop](src/native.rs) and [workers](src/engine.rs) |

## Desktop integration

[The actions panel](src/ui/hub.rs) creates the window list on demand. [Windows operations](src/windows/desktop.rs) checks window ownership before activation and runs Explorer file operations on a separate COM thread. Keep power actions behind explicit confirmation. The tray passes a shortcut index to the UI. It never evaluates user text as a command.

Use the same shortcut validation for editing, loading and importing. A profile checksum detects accidental changes. It does not authenticate the sender. Check the review screen and cancel path when changing the format.

## From a keystroke to a result

1. `Launcher::search` handles the home screen, commands, calculations and exact aliases. It clears old results and pending Enter actions when the query changes.
2. `Engine::submit` advances the generation and invalidates the previous reply. The worker takes the newest queued request. Direct folder browsing uses Windows directory enumeration. Other queries search an immutable index snapshot.
3. `Index::search_until` checks shortcuts and apps, then scans blocks. Directory and row masks reject impossible matches. The matcher verifies candidates, applies filters and ranks hits.
4. Ordinary queries count all matches and retain the best 50. Wildcards keep matching row IDs or reference entire blocks. `Results::get` resolves a visible row without constructing every full path.
5. `Reply::publish` checks the generation while holding the reply lock. A late reply must never replace a newer search or retain blocks after idle release.

### Matching rules to preserve

- A filename mask can rule out a match. A set bit can also represent a different character because some letters and digits share bits. Names containing non-ASCII bytes use an all-ones mask.
- The single-character shortcut applies to ASCII letters and digits in ordinary filenames without negative terms. App names still need executable, separator and initials handling. Unicode names keep the full matcher.
- Once the ranked list is full of prefixes or better, a weaker match can only affect the total. Continue counting it. Compare optimized results with the reference matcher for both ordering and count.
- Repeated filenames can share storage. Each row keeps its own size, kind and directory. Removing one directory must leave the others searchable.

## Cache and background behavior

The default cache lives at `%LOCALAPPDATA%\QuickShell\files-v2.bin`. Portable mode uses `Data/files-v2.bin`. The QSIX0002 format stores UTC day numbers. A block with a shared day uses one value, and mixed blocks use a 16-bit value per row. Keep the dates aligned with names and sizes during live updates. The loader checks the age, roots, exclusions, record bounds and checksum before publishing the restored data. It rejects caches at least 24 hours old. The scanner verifies changed folders after restoration. Custom folder searches bypass the default cache.

Packaged Windows apps have a shell identity instead of a normal executable path. Rebuild these entries from Windows registrations. Keep shell activation separate from command execution. Only an explicit user action should run a command.

## Verify a change

Run from the repository root with the Windows x64 MSVC toolchain.

```powershell
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
cargo build --release --locked
```

The following checks depend on the local machine. Run them individually.

| Command after `cargo test --release --locked` | Prerequisite |
| --- | --- |
| `warmed_snapshot -- --ignored --nocapture` | A valid, recent default cache. Prints median search times over 13 runs. |
| `live_drives -- --ignored --nocapture` | Permission to scan local drives. Reports entry counts and filename storage. |
| `live_background -- --ignored --nocapture` | QuickShell already running and hidden in the tray. |
| `registered_app_search_and_icon -- --ignored` | Set `$env:QS_TEST_APP` to the display name of an installed packaged app. |
| `file_operation_roundtrip -- --ignored` | Explorer file operations and a writable temporary directory. Uses a disposable fixture. |
| `optional_costs -- --ignored --nocapture` | A valid default cache. Compares misses and incremental update costs. |

For performance comparisons, keep the cache and build profile identical. Check entry counts, result totals and ordering before comparing times. Search timings exclude drawing, icon loading and keyboard input. Filename storage is only one part of process memory.

To generate the Rust API reference, run `cargo doc --no-deps --document-private-items` and open `target/doc/quickshell/index.html`.
