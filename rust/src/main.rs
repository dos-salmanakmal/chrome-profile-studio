#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{IconData, ViewportBuilder};
use std::sync::mpsc::channel;
use studio::core::Paths;
use studio::start::{self, Request};
use studio::ui::{Launch, Studio};
use studio::{tray, ui};

// A debug build can be pointed at made-up folders: then nothing of the real
// Chrome, the notification area or the start-up list is touched. STUDIO_STEPS
// names a list of clicks to go through (see ui/replay.rs); STUDIO_TRAY adds the
// notification area icon.
fn trial() -> Option<Paths> {
    let root = std::env::var_os("STUDIO_TRIAL").filter(|_| cfg!(debug_assertions))?;
    let root = std::path::PathBuf::from(root);
    Some(Paths { user_root: root.join("User Data"), app_root: root.join("App"), desktops: vec![root.join("Desktop")] })
}

fn main() -> eframe::Result {
    let trial = trial();
    let real = trial.is_none();
    let in_tray = real || std::env::var_os("STUDIO_TRAY").is_some();
    if real && start::moved_out_of_package() {
        return Ok(());
    }
    let paths = trial.unwrap_or_else(Paths::real);
    let first = start::request(std::env::args().skip(1));
    // It runs on in the notification area, so a second start only hands its
    // request to the first.
    if real && !start::first() {
        if first != Request::Tray {
            start::send(&paths.app_root, &first);
        }
        return Ok(());
    }
    let icon = ui::look::app_icon();
    let (width, height) = icon.dimensions();
    // The window always shows for its first frame, so one that is to stay hidden
    // spends it off the screen, and so does one with replayed clicks.
    let away = first != Request::Show || (!real && std::env::var_os("STUDIO_STEPS").is_some());
    let mut viewport = ViewportBuilder::default().with_maximized(real && !away);
    if away {
        viewport = viewport.with_position([6000.0, 100.0]).with_active(false);
    }
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_title("Chrome Profile Studio")
            .with_inner_size([1584.0, 938.0])
            .with_min_inner_size([1280.0, 800.0])
            .with_icon(IconData { rgba: icon.into_raw(), width, height }),
        centered: !away,
        ..Default::default()
    };
    eframe::run_native(
        "Chrome Profile Studio",
        options,
        Box::new(move |cc| {
            let (tell, requests) = channel();
            let pass_on = || {
                let (tell, ctx) = (tell.clone(), cc.egui_ctx.clone());
                move |request| {
                    let _ = tell.send(request);
                    ctx.request_repaint();
                }
            };
            if real {
                start::listen(paths.app_root.clone(), pass_on());
            }
            if in_tray {
                tray::start(pass_on());
            }
            Ok(Box::new(Studio::new(cc, Launch { paths, real, in_tray, first, requests })))
        }),
    )
}
