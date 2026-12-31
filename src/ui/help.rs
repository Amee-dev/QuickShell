//! F1 opens a read-only guide over the current search or preferences.
use super::*;

#[derive(Default)]
pub(super) struct Guide {
    page: usize,
    copied: Option<&'static str>,
}

struct Topic {
    title: &'static str,
    intro: &'static str,
    entries: &'static [(&'static str, &'static str)],
}

const TOPICS: &[Topic] = &[
    Topic {
        title: "Find & open",
        intro: "Type a name in the launcher. Check the path before opening a file or program.",
        entries: &[
            (
                "notepad",
                "Use Up and Down to select, then Enter to open. Pins appear above recent apps. A missing, extra, swapped or mistyped letter can suggest an app when there are no matches.",
            ),
            (
                "drive:d ext:pdf",
                "Combine filters. Use in:games to match a folder path. Try size:>1gb or size:<500kb to narrow results.",
            ),
            (
                "*.rs",
                "A star matches any sequence and ? matches one character. Patterns list every match. Ordinary text shows the best 50.",
            ),
            (
                "*.pdf -invoice",
                "Exclude filenames containing invoice. Add another minus term to exclude more names.",
            ),
            (
                r"%USERPROFILE%\",
                "End a local path with a backslash to browse its direct children. Alt+Right enters the selected folder and Alt+Left goes up. Enter opens in Windows.",
            ),
            (
                "Pins & aliases",
                "Right-click a result to pin it or give it a short name. Save the alias in Settings, then type that exact name to use it.",
            ),
            (
                "appdata",
                "Jump to a known folder. Try downloads, home, temp, %appdata% or startup.",
            ),
            (
                "Preview & actions",
                "F3 shows details and up to 12 KiB of supported text. Right-click to copy a path, reveal an item or request elevation for an executable.",
            ),
        ],
    },
    Topic {
        title: "Workspaces",
        intro: "Press Ctrl+K and choose Saved shortcuts. Type a saved name in the launcher and press Enter to run it.",
        entries: &[
            (
                "Create workspace",
                "Add up to 16 file or folder paths, app aliases or HTTPS links, one per line. Use Edit alias on a result first to name an installed app. Review every target before saving.",
            ),
            (
                "Save current search",
                "Run a search, then open Ctrl+K and select Save current search. Give it a unique name. Saved searches never execute commands.",
            ),
            (
                "Global shortcuts",
                "In the shortcut editor choose Search, Workspace, Action or Alias. Record Ctrl or Alt with a letter, number, Space or F1–F11. Shift is optional.",
            ),
            (
                "Ctrl+J",
                "Find an open window by title. Use Up and Down to select it. Enter switches windows and Esc returns to search.",
            ),
            (
                "System controls",
                "Use Ctrl+K to open Windows Settings, lock, sleep, restart or shut down. Save your work first.",
            ),
            (
                "File actions",
                "Right-click a file or folder to rename, copy, move or recycle it. Review the target before confirming. Use F5 if the listing is stale.",
            ),
        ],
    },
    Topic {
        title: "Filters & math",
        intro: "Combine filters with a name or use them alone. Times are based on UTC calendar days.",
        entries: &[
            (
                "type:images modified:7d",
                "Images modified today or in the previous six days. Other categories include docs, code, archives, audio and video. Try modified:today, week or month (30 days).",
            ),
            (
                "ext:pdf,docx -draft",
                "Search multiple extensions and exclude names containing draft.",
            ),
            (
                "=sqrt(144)+15%*200",
                "Use sqrt, abs, round, log, ln, sin, cos and tan (radians). Use =hex 255 or =dec FF. Ctrl+K opens Calculator history for the last 20 copied answers until exit.",
            ),
            (
                "1 GiB to MiB",
                "Convert storage, time, length, mass or temperature. Try 32 F to C or 5 km to mi. Enter copies the number.",
            ),
            (
                "gh rust",
                "Search GitHub in your browser. Use g for Google or yt for YouTube. The query leaves QuickShell only when you choose Open or press Enter.",
            ),
        ],
    },
    Topic {
        title: "Commands",
        intro: "Use CMD and PowerShell in any theme. Commands can change files and system settings. Review the entire line before running it.",
        entries: &[
            (
                "cmd ipconfig",
                "Start a line with cmd and a space. Press Enter or click Run. Typing alone never executes a command.",
            ),
            (
                "ps Get-Date",
                "Use ps or powershell followed by a space. Each run starts a new non-interactive shell with your Windows permissions.",
            ),
            (
                "Open terminal here",
                "Right-click a folder or file and choose CMD or PowerShell to open a separate terminal in that directory. Disabling shell commands also hides these actions.",
            ),
            (
                "Working folder",
                "Commands start in your profile or the folder chosen with Ctrl+O. Directory and variable changes last for one run.",
            ),
            (
                "Stop & copy",
                "Esc stops the active command. Hiding keeps it running. Copy takes the captured output, limited to the first 256 KiB.",
            ),
            (
                "Recall",
                "Type cmd or ps and use Up or Down. History is shared across shells. Check the recalled prefix before pressing Enter. Clear or disable history in the Commands tab.",
            ),
            (
                "Literal search",
                "To find names beginning with cmd or ps, quote the full search or turn off commands in Settings.",
            ),
        ],
    },
    Topic {
        title: "Keyboard",
        intro: "Use the theme menu for Settings and Help. Esc returns to the previous view.",
        entries: &[
            (
                "Tab  ·  Up / Down",
                "Tab cycles filters. Shift+Tab goes back. Use Up and Down to move between results. Page Up and Page Down jump through long lists.",
            ),
            (
                "Enter  ·  Ctrl+Enter",
                "Open the selected result or reveal it in Explorer. Enter copies calculator answers and executes explicit shell input.",
            ),
            (
                "Ctrl+K",
                "Filter quick actions, move with the arrow keys and press Enter. Esc returns to your search.",
            ),
            ("Ctrl+Shift+P", "Copy the selected result’s full path."),
            (
                "Ctrl+O  ·  F5",
                "Choose or reset a search folder. F5 rebuilds the index after a drive change or stale result.",
            ),
            ("F3  ·  F8", "Preview a result or cycle themes."),
            (
                "Ctrl+,  ·  F1",
                "Open Settings or toggle this guide. Use Left and Right to change sections in Settings or Help. Ctrl+S saves settings.",
            ),
            (
                "Esc  ·  Ctrl+Q",
                "Stop a command, clear the search or hide the empty launcher. Ctrl+Q quits, including the tray process.",
            ),
        ],
    },
    Topic {
        title: "Themes & tools",
        intro: "F8 switches layouts. Search, shell commands and the calculator work in every theme.",
        entries: &[
            (
                "Classic",
                "A compact search bar with horizontal filters and a location picker.",
            ),
            (
                "Legacy",
                "A sidebar with a grid of recent apps. Use the arrow keys to move around the grid.",
            ),
            (
                "Dev",
                "A terminal-style prompt with numbered rows. In Dev, try hex 255, dec FF, uuid or unix now. Enter copies the result.",
            ),
            (
                "250*4+15",
                "Calculate inline. Start with = to make arithmetic explicit. Use parentheses, ^ for powers and % for remainders.",
            ),
            (
                "Appearance",
                "Select Classic or Legacy and enable Glass to adjust shared opacity, blur and fog. Fog softens background contrast. Dev stays opaque. Ctrl+S saves.",
            ),
            (
                "Colors",
                "In Appearance, choose a layout and open Colors. Pick a preset or set background, UI icons, text and selection separately. Ctrl+S saves.",
            ),
        ],
    },
    Topic {
        title: "Settings & data",
        intro: "QuickShell stores preferences in the portable Data folder. Portable mode stores the index there too.",
        entries: &[
            (
                "Search",
                "Choose drives, exclude directories or keep the launcher visible after opening a result. Windows shortcuts and known folder destinations remain available. Automatic scans skip Windows, hidden and system entries, reparse points and common build folders.",
            ),
            (
                "Live updates",
                "Windows reports changes while the index is loaded. Changes are grouped briefly. Use F5 if files or sizes look stale.",
            ),
            (
                "Index & memory",
                "The cache contains paths, sizes and dates. Choose Portable mode for Data or leave it off for Local AppData. Disabling caching removes the selected cache. The idle timer releases the in-memory index and stops watching drives while hidden.",
            ),
            (
                "Profiles",
                "Ctrl+K exports or imports settings, shortcuts and pins. Only import trusted profiles. Check the paths before saving.",
            ),
            (
                "Ranking",
                "Launch counts break ties between similarly relevant apps. Right-click a recent app to forget its entry and count. Clear all resets the list.",
            ),
            (
                "Diagnostics",
                "Check memory, last search time, scan duration and skipped paths in Settings. F5 starts a new scan. Reset section changes only that section until you save.",
            ),
            (
                "Tray",
                "Right-click the tray icon to toggle Start at sign-in or quit. Record a combination using Ctrl or Alt and a letter, number, Space or F1 to F11 under Shortcuts.",
            ),
        ],
    },
];

impl Launcher {
    pub(super) fn guide(&mut self, ctx: &Context) {
        let accent = self.accent();
        let active = self.help.as_mut().unwrap();
        let mut close = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let step = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if step(Key::ArrowRight) {
            active.copied = None;
            active.page = (active.page + 1) % TOPICS.len();
        }
        if step(Key::ArrowLeft) {
            active.copied = None;
            active.page = (active.page + TOPICS.len() - 1) % TOPICS.len();
        }
        let size = vec2(710., 472.);
        if (ctx.content_rect().size() - size).length() > 1. {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        }
        extras::sidebar(
            ctx,
            "guide-nav",
            "Help",
            Color32::from_rgb(14, 17, 23),
            |ui| {
                for (i, t) in TOPICS.iter().enumerate() {
                    if extras::nav_button(ui, t.title, active.page == i, accent) {
                        active.copied = None;
                        active.page = i;
                    }
                }
                ui.add_space(12.);
                ui.label(RichText::new("Left / Right   Topics").size(12.).color(DIM));
                ui.separator();
                ui.label(
                    RichText::new("Click an example to copy it.")
                        .size(12.)
                        .color(DIM),
                );
                ui.add_space(8.);
                ui.label(RichText::new("Show launcher").size(12.).color(DIM));
                ui.label(if self.tray.hotkey {
                    extras::shortcut_name(self.engine.settings.shortcut)
                } else {
                    "Shortcut unavailable".to_owned()
                });
            },
        );
        CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(20))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(10., 8.);
                let topic = &TOPICS[active.page];
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(topic.title)
                            .font(legacy::heading(21.))
                            .color(LIGHT),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close |= ui.button("Back   Esc").clicked();
                    });
                });
                ui.label(RichText::new(topic.intro).color(DIM));
                ui.separator();
                ScrollArea::vertical()
                    .id_salt(("guide", active.page))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 5.;
                        ui.set_width(ui.available_width() - 10.);
                        for &(title, detail) in topic.entries {
                            let example = matches!(
                                title,
                                "type:images modified:7d"
                                    | "ext:pdf,docx -draft"
                                    | "=sqrt(144)+15%*200"
                                    | "1 GiB to MiB"
                                    | "gh rust"
                                    | "notepad"
                                    | "drive:d ext:pdf"
                                    | "*.rs"
                                    | "*.pdf -invoice"
                                    | r"%USERPROFILE%\"
                                    | "appdata"
                                    | "cmd ipconfig"
                                    | "ps Get-Date"
                                    | "250*4+15"
                            );
                            if example {
                                let response = ui
                                    .add(
                                        Button::new(RichText::new(title).monospace().color(accent))
                                            .fill(PANEL),
                                    )
                                    .on_hover_text("Copy example");
                                if response.clicked() {
                                    ctx.copy_text(title.to_owned());
                                    active.copied = Some(title);
                                }
                                if active.copied == Some(title) {
                                    ui.painter().text(
                                        response.rect.right_center() + vec2(8., 0.),
                                        Align2::LEFT_CENTER,
                                        "Copied",
                                        FontId::proportional(12.),
                                        DIM,
                                    );
                                }
                            } else {
                                ui.label(RichText::new(title).strong().color(LIGHT));
                            }
                            ui.label(RichText::new(detail).color(Color32::from_gray(195)));
                            ui.add_space(5.);
                        }
                    });
            });
        if close {
            self.help = None;
            ctx.request_repaint();
        }
    }
}
