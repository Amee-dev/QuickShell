#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod catalog;
mod command;
mod engine;
mod history;
mod icons;
mod search;
mod startup;
mod tray;
mod ui;
mod windows;

fn main() -> eframe::Result {
    let arg = std::env::args_os().nth(1);
    let option = arg.as_deref().and_then(|s| s.to_str());
    if matches!(option, Some("--enable-startup" | "--disable-startup")) {
        if startup::set(option == Some("--enable-startup")).is_err() {
            std::process::exit(1);
        }
        return Ok(());
    }
    let background = option == Some("--background");
    let Some(tray) = tray::Tray::start(background) else {
        return Ok(());
    };
    if background && !tray.wait_for_open() {
        return Ok(());
    }
    let mut launcher = ui::Launcher::new(ui::Theme::load(), tray);
    loop {
        let options = eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default()
                .with_icon(eframe::egui::IconData {
                    width: 64,
                    height: 64,
                    rgba: include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba")).to_vec(),
                })
                .with_inner_size(launcher.theme.size(true, 0))
                .with_decorations(false)
                .with_resizable(false),
            centered: true,
            run_and_return: true,
            ..Default::default()
        };
        eframe::run_native(
            "QuickShell",
            options,
            Box::new(|cc| {
                launcher.attach(cc);
                Ok(Box::new(ui::View(&mut launcher)))
            }),
        )?;
        launcher.detach();
        if !launcher.tray.suspended() {
            break;
        }
        if !launcher.tray.wait_for_resume() {
            launcher.release_index();
            if !launcher.tray.wait_for_open() {
                break;
            }
        }
    }
    Ok(())
}
