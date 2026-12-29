#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod catalog;
mod command;
mod data;
mod engine;
mod history;
mod icons;
mod native;
mod search;
mod settings;
mod startup;
mod tools;
mod tray;
mod ui;
mod watch;
mod windows;

fn main() -> Result<(), Box<dyn std::error::Error>> {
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
    let mut desktop = native::Desktop::new()?;
    loop {
        desktop.show(&mut launcher)?;
        launcher.detach();
        if !launcher.tray.suspended() {
            break;
        }
        if !launcher.tray.wait_for_resume(launcher.idle()) {
            launcher.release_index();
            if !launcher.tray.wait_for_open() {
                break;
            }
        }
    }
    Ok(())
}
