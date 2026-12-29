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
                "Use Up and Down to select, then Enter to open. The empty field lists up to ten apps you opened here.",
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
                "Cycle filters and move between results. Page Up and Page Down jump through long lists.",
            ),
            (
                "Enter  ·  Ctrl+Enter",
                "Open the selected result or reveal it in Explorer. Enter copies calculator answers and executes explicit shell input.",
            ),
            ("Ctrl+Shift+P", "Copy the selected result’s full path."),
            (
                "Ctrl+O  ·  F5",
                "Choose or reset a search folder. F5 rebuilds the index after a drive change or stale result.",
            ),
            ("F3  ·  F8", "Preview a result or cycle themes."),
            (
                "Ctrl+,  ·  F1",
                "Open Settings or toggle this guide. Use Left and Right here to switch topics.",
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
                "Pick a layout, accent and interface scale in Settings. Save applies the changes. Back discards unsaved edits.",
            ),
        ],
    },
    Topic {
        title: "Settings & data",
        intro: "QuickShell stores preferences in the portable Data folder. The search index stays on this computer.",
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
                "Cache & memory",
                "The Local AppData cache contains paths and sizes. Disable caching and save to remove it. The idle timer releases the in-memory index and stops watching drives while hidden.",
            ),
            (
                "Ranking",
                "Launch counts break ties between similarly relevant apps. Right-click a recent app to forget its entry and count. Clear all resets the list.",
            ),
            (
                "Tray",
                "Right-click the tray icon to toggle Start at sign-in or quit. Set the global shortcut in the Shortcuts tab.",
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
            active.page = (active.page + 1) % TOPICS.len();
        }
        if step(Key::ArrowLeft) {
            active.page = (active.page + TOPICS.len() - 1) % TOPICS.len();
        }
        let size = vec2(710., 472.);
        if (ctx.content_rect().size() - size).length() > 1. {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        }
        CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(18))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(12., 8.);
                ui.horizontal(|ui| {
                    ui.heading(RichText::new("QuickShell Help").color(LIGHT));
                    ui.label(RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).color(DIM));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Back    Esc").clicked() {
                            close = true;
                        }
                    });
                });
                ui.separator();
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(155., ui.available_height()),
                        Layout::top_down(Align::Min),
                        |ui| {
                            for (i, t) in TOPICS.iter().enumerate() {
                                let selected = active.page == i;
                                let name = RichText::new(t.title).color(if selected {
                                    accent
                                } else {
                                    LIGHT
                                });
                                if ui
                                    .add_sized([153., 32.], Button::new(name).selected(selected))
                                    .clicked()
                                {
                                    active.page = i;
                                }
                            }
                            ui.add_space(12.);
                            ui.label(RichText::new("Left / Right   Topics").small().color(DIM));
                            ui.separator();
                            ui.label(
                                RichText::new("Click an example to copy it.")
                                    .small()
                                    .color(DIM),
                            );
                            ui.add_space(8.);
                            ui.label(RichText::new("Show launcher").small().color(DIM));
                            ui.label(if self.tray.hotkey {
                                extras::KEYS[self.engine.settings.shortcut]
                            } else {
                                "Shortcut unavailable"
                            });
                        },
                    );
                    ui.vertical(|ui| {
                        let topic = &TOPICS[active.page];
                        ui.heading(RichText::new(topic.title).color(accent));
                        ui.label(RichText::new(topic.intro).color(DIM));
                        ui.separator();
                        ScrollArea::vertical()
                            .id_salt(("guide", active.page))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 5.;
                                for &(title, detail) in topic.entries {
                                    let example = matches!(
                                        title,
                                        "notepad"
                                            | "drive:d ext:pdf"
                                            | "*.rs"
                                            | "appdata"
                                            | "cmd ipconfig"
                                            | "ps Get-Date"
                                            | "250*4+15"
                                    );
                                    if example {
                                        let response = ui
                                            .add(
                                                Button::new(
                                                    RichText::new(title).monospace().color(accent),
                                                )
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
                });
            });
        if close {
            self.help = None;
            ctx.request_repaint();
        }
    }
}
