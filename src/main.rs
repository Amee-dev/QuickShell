#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod catalog;
mod engine;
mod history;
mod icons;
mod search;
mod ui;
mod windows;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([660., 186.])
            .with_decorations(false)
            .with_resizable(false),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "QuickShell",
        options,
        Box::new(|cc| Ok(Box::new(ui::Launcher::new(&cc.egui_ctx)))),
    )
}
