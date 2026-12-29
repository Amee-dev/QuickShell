# QuickShell

A small Windows launcher I built in Rust. I wanted to type `notepad` to open an app and `*.pdf` to find a file, all in the same search box.

## Try it

Download [QuickShell.exe](https://github.com/Amee-dev/QuickShell/releases/download/v0.1.0/QuickShell.exe) and run it. No installer needed.

This first version looks for apps in the Start menu and files in Desktop, Downloads and Documents. Use **Choose folder** to search somewhere else.

| Shortcut | What it does |
| --- | --- |
| Ctrl + Alt + Space | Bring QuickShell forward while it's running |
| Tab | Switch between All, Apps, Files and Folders |
| Enter | Open the selected result |
| Ctrl + Enter | Show it in File Explorer |
| F5 | Refresh the index |

The empty search box shows up to ten apps you've opened through QuickShell. Their paths are saved in `quickshell-apps.txt` beside the executable. Search terms aren't saved.

## Build

On Windows with stable Rust, the MSVC build tools and a Windows SDK, run `cargo build --release --locked`.

The search design was inspired by [HyperSearch in RustyFiles](https://github.com/gelenmedya/rustyfiles).
