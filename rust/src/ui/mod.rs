// The window: the rail on the left, the page beside it, and whatever is on top.
pub mod add;
pub mod asks;
pub mod deleted;
pub mod home;
pub mod look;
pub mod map;
#[cfg(debug_assertions)]
mod replay;

use crate::core::{Buttons, Core, Paths, Tone};
use crate::panel::Said;
use crate::settings::{self, Settings};
use crate::start::Request;
use crate::view::View;
use crate::worker::Worker;
use eframe::egui::*;
use look::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Home,
    Add,
    Deleted,
}

const TOAST: Duration = Duration::from_secs(9);

pub struct Studio {
    pub(crate) worker: Worker,
    pub(crate) view: Arc<View>,
    pub(crate) art: Art,
    pub(crate) settings: Settings,
    pub(crate) window: isize,
    paths: Paths,
    real: bool, // false in a trial run on made-up folders
    in_tray: bool, // closing the window only hides it
    restored: Option<Receiver<crate::jsn::Obj>>, // the settings out of a backup
    page: Page,
    said: String,
    toast_until: Option<Instant>,
    batch_running: bool,
    chrome_found: bool,
    requests: Receiver<Request>,
    hidden: bool,
    // Started off the screen: hidden after its first frame, brought in when shown.
    away: bool,
    first_frame: bool,
    quitting: bool,
    pub(crate) list: home::List,
    pub(crate) map: map::Map,
    pub(crate) form: add::Form,
    pub(crate) over: asks::Over,
    #[cfg(debug_assertions)]
    replay: Option<replay::Replay>,
}

pub struct Launch {
    pub paths: Paths,
    pub real: bool,
    pub in_tray: bool,
    pub first: Request,
    pub requests: Receiver<Request>,
}

impl Studio {
    pub fn new(cc: &eframe::CreationContext<'_>, launch: Launch) -> Studio {
        look::install(&cc.egui_ctx);
        cc.egui_ctx.set_theme(Theme::Light);
        let settings = Settings::load(&launch.paths.file("settings.ini"));
        let worker = Worker::start(launch.paths.clone(), settings.chrome.clone(), launch.real, cc.egui_ctx.clone());
        if launch.real {
            let _ = settings::start_with_windows(settings.start_with_windows);
        }
        let window = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
            _ => 0,
        };
        let mut studio = Studio {
            worker,
            view: Default::default(),
            art: Art::new(&cc.egui_ctx),
            window,
            paths: launch.paths,
            real: launch.real,
            in_tray: launch.in_tray,
            restored: None,
            page: Page::Home,
            said: String::new(),
            toast_until: None,
            batch_running: false,
            chrome_found: Path::new(&settings.chrome).is_file(),
            requests: launch.requests,
            hidden: launch.first != Request::Show,
            away: launch.first != Request::Show,
            first_frame: true,
            quitting: false,
            list: Default::default(),
            map: Default::default(),
            form: add::Form::new(&settings),
            over: Default::default(),
            #[cfg(debug_assertions)]
            replay: (!launch.real).then(replay::Replay::from_env).flatten(),
            settings,
        };
        if let Request::Project(id) = launch.first {
            studio.open_project_quietly(id);
        }
        studio
    }

    // Hands the Core something to do. What it says is shown when it is done.
    pub(crate) fn run(&mut self, job: impl FnOnce(&mut Core) -> Said + Send + 'static) {
        if self.batch_running && self.worker.busy() {
            self.say("Wait for the current batch to finish first.");
            return;
        }
        self.batch_running = false;
        self.worker.run(job);
    }

    pub(crate) fn run_batch(&mut self, batch: crate::batch::Batch) {
        if self.batch_running && self.worker.busy() {
            return self.say("Wait for the current batch to finish first.");
        }
        let (tell, created) = std::sync::mpsc::channel();
        self.form.sent = Some((batch.clone(), created));
        self.run(move |core| {
            core.create_batch(&batch, || {
                let _ = tell.send(());
            })
        });
        self.batch_running = true;
        self.say("Creating profiles...");
    }

    pub(crate) fn say(&mut self, line: &str) {
        self.said = line.into();
        self.toast_until = Some(Instant::now() + TOAST);
    }

    pub(crate) fn save_settings(&mut self) {
        self.chrome_found = Path::new(&self.settings.chrome).is_file();
        if let Err(error) = self.settings.save(&self.paths.file("settings.ini")) {
            self.say(&format!("Could not save the settings: {error}"));
        }
    }

    pub(crate) fn set_startup(&mut self, on: bool) {
        self.settings.start_with_windows = on;
        if self.real {
            if let Err(error) = settings::start_with_windows(on) {
                self.say(&format!("Windows did not accept that start-up setting: {error}"));
            }
        }
    }

    pub(crate) fn go(&mut self, page: Page) {
        self.page = page;
        self.list.ticks = HashSet::new();
        // The moment to look for profiles deleted in Chrome itself, which
        // leave no trace for the app to be told about.
        if page == Page::Deleted {
            self.run(Core::catch_up);
        }
    }

    fn open_project_quietly(&mut self, id: String) {
        self.run(move |core| {
            let said = core.open_project(&id);
            let (Ok(line) | Err(line)) = &said;
            crate::tray::hint("Chrome Profile Studio", line);
            said
        });
    }

    fn show_window(&mut self, ctx: &Context) {
        self.hidden = false;
        if std::mem::take(&mut self.away) {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(60.0, 40.0)));
            ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn quit(&mut self, ctx: &Context) {
        if self.worker.busy() {
            self.show_window(ctx);
            let body = "Please let the work in progress finish first, then choose Quit again.";
            self.worker.show("Still working", body, Buttons::Ok, Tone::Info);
            return;
        }
        self.quitting = true;
        crate::tray::remove();
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    // ---------------------------------------------------------- the frame --
    fn rail(&mut self, ui: &mut Ui) {
        let skin = skin(ui);
        ui.add_space(18.0);
        ui.vertical_centered(|ui| {
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
            paint_texture(ui.painter(), &self.art.logo, rect, Color32::WHITE);
            response.on_hover_text("Chrome Profile Studio");
            ui.add_space(16.0);
            let mut go = None;
            for (page, name, icon) in [
                (Page::Home, "Home", glyph::HOME),
                (Page::Add, "Add profiles", glyph::ADD_PEOPLE),
                (Page::Deleted, "Deleted", glyph::TRASH),
            ] {
                if rail_button(ui, skin, name, icon, self.page == page).clicked() {
                    go = Some(page);
                }
            }
            if let Some(page) = go {
                self.go(page);
            }
            ui.add_space((ui.available_height() - 2.0 * 66.0 - 12.0).max(8.0));
            if rail_button(ui, skin, "Settings", glyph::SLIDERS, false).clicked() {
                self.over.open_settings(&self.settings);
            }
            if rail_button(ui, skin, "About", glyph::ABOUT, false).clicked() {
                let page = "https://github.com/dos-salmanakmal/chrome-profile-studio";
                ui.open_url(OpenUrl::new_tab(page));
            }
        });
    }

    fn header(&mut self, ui: &mut Ui) {
        let skin = skin(ui);
        let title = match self.page {
            Page::Home => "Profiles overview",
            Page::Add => "Add profiles",
            Page::Deleted => "Deleted",
        };
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 74.0), Layout::left_to_right(Align::Center), |ui| {
            ui.add_space(8.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
            paint_texture(ui.painter(), &self.art.chrome, rect, Color32::WHITE);
            soft(ui, "Chrome", 13.0);
            soft(ui, "/", 13.0);
            text(ui, title, semi(27.0), skin.ink);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(26.0);
                let dark = ui.visuals().dark_mode;
                if btn("Theme", Kind::Quiet).glyph(glyph::MOON).height(36.0).show(ui).clicked() {
                    ui.ctx().set_theme(if dark { Theme::Light } else { Theme::Dark });
                }
                if self.chrome_found {
                    text(ui, "Chrome connected", plain(12.0), skin.ink);
                    let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    paint_glyph(ui.painter(), glyph::CHECK, rect.center(), 14.0, OPEN, 1.6);
                } else if btn("Chrome not found", Kind::Danger).height(36.0).show(ui).clicked() {
                    self.over.open_settings(&self.settings);
                }
            });
        });
    }

    fn footer(&mut self, ui: &mut Ui) {
        let line = if self.said.is_empty() { self.summary() } else { self.said.clone() };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let skin = skin(ui);
        ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, skin.line));
        let at = rect.left_center() + vec2(8.0, 0.0);
        clipped(ui, ui.painter(), at, &line.replace('\n', " "), plain(11.5), skin.soft, rect.width() - 40.0);
    }

    fn summary(&self) -> String {
        let view = &self.view;
        if !view.ready {
            return "Reading Chrome...".into();
        }
        format!(
            "{} profiles. {} of Chrome's {} picture slots are in use. Archive holds {}.",
            view.profiles.len(),
            view.slots_used,
            crate::avatar::COUNT,
            view.kept_total
        )
    }

    fn toast(&mut self, ctx: &Context) {
        let Some(until) = self.toast_until else { return };
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || self.said.is_empty() {
            self.toast_until = None;
            return;
        }
        ctx.request_repaint_after(left);
        let shown = Area::new(Id::unique("toast"))
            .order(Order::Tooltip)
            .sense(Sense::click())
            .anchor(Align2::RIGHT_BOTTOM, vec2(-30.0, -28.0))
            .show(ctx, |ui| {
                Frame::new().fill(LIGHT.main).corner_radius(16).inner_margin(Margin::symmetric(16, 11)).show(ui, |ui| {
                    ui.set_max_width(500.0);
                    ui.add(Label::new(RichText::new(&self.said).font(plain(12.5)).color(Color32::WHITE)).wrap());
                })
            });
        if shown.response.clicked() {
            self.toast_until = None;
        }
    }
}

fn rail_button(ui: &mut Ui, skin: &Skin, name: &str, icon: &str, on: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(66.0, 60.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    let pointed = on || response.hovered() || response.has_focus();
    let square = Rect::from_center_size(rect.center_top() + vec2(0.0, 20.0), Vec2::splat(40.0));
    let (fill, ink) = if pointed { (skin.button, skin.ink) } else { (skin.card, skin.soft) };
    let line = if on { skin.button_line } else { skin.card_line };
    ui.painter().rect(square, 13, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    paint_glyph(ui.painter(), icon, square.center(), 18.0, ink, 1.35);
    let font = if on { semi(10.0) } else { plain(10.0) };
    ui.painter().text(square.center_bottom() + vec2(0.0, 11.0), Align2::CENTER_CENTER, name, font, ink);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

impl eframe::App for Studio {
    #[cfg(debug_assertions)]
    fn raw_input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        let busy = self.worker.busy() || !self.view.ready;
        if let Some(replay) = &mut self.replay {
            replay.step(ctx, input, busy);
        }
    }

    // Runs for a hidden window too.
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        #[cfg(debug_assertions)]
        if self.replay.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if std::mem::take(&mut self.first_frame) && self.hidden {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        {
            let mut shown = self.worker.shown();
            if !Arc::ptr_eq(&self.view, &shown.view) {
                self.view = shown.view.clone();
                self.art.tidy();
            }
            let said = shown.said.take();
            let asked = !shown.asks.is_empty();
            drop(shown);
            if let Some(line) = said {
                self.say(&line);
            }
            if asked && self.hidden {
                self.show_window(ctx);
            }
        }
        if let Some(settings) = self.restored.as_ref().and_then(|r| r.try_recv().ok()) {
            self.settings.take_over(&settings);
            self.form.store_url = self.settings.store_url.clone();
            self.form.extension = self.settings.extension;
            self.set_startup(self.settings.start_with_windows);
            self.save_settings();
        }
        while let Ok(request) = self.requests.try_recv() {
            match request {
                Request::Show => self.show_window(ctx),
                Request::Project(id) => self.open_project_quietly(id),
                Request::Quit => self.quit(ctx),
                Request::Tray => {}
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.in_tray {
            // The X hides the window; the app keeps the taskbar pictures right
            // from the notification area.
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            crate::tray::cover(self.window);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.hidden = true;
            if !self.settings.tray_hint_shown {
                self.settings.tray_hint_shown = true;
                self.save_settings();
                crate::tray::hint(
                    "Still running",
                    "Chrome Profile Studio keeps your taskbar pictures right from here. Right-click this icon and \
                     choose Quit to stop it.",
                );
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let skin = skin(ui);
        let whole = ui.max_rect();
        ui.painter().rect_filled(whole, 0, skin.backdrop);
        let app = whole.shrink(12.0);
        ui.painter().rect(app, 28, skin.page, Stroke::new(1.0, skin.card), StrokeKind::Inside);
        let rail = app.with_max_x(app.left() + 86.0);
        self.rail(&mut ui.new_child(UiBuilder::new().max_rect(rail.with_max_y(app.bottom() - 14.0))));
        let mut work = ui.new_child(UiBuilder::new().max_rect(app.with_min_x(rail.right())));
        work.spacing_mut().item_spacing.y = 0.0;
        self.header(&mut work);
        let page = work.available_rect_before_wrap();
        let body = page.with_max_y(page.bottom() - 36.0);
        let mut inner = work.new_child(UiBuilder::new().max_rect(body).id_salt("page"));
        inner.set_clip_rect(body.expand2(vec2(2.0, 0.0)));
        match self.page {
            Page::Home => self.home(&mut inner),
            Page::Add => self.add_page(&mut inner),
            Page::Deleted => self.deleted_page(&mut inner),
        }
        let foot = page.with_min_y(page.bottom() - 36.0);
        self.footer(&mut work.new_child(UiBuilder::new().max_rect(foot).id_salt("foot")));
        self.overlays(ui.ctx());
        self.toast(ui.ctx());
        if self.worker.busy() && self.worker.shown().asks.is_empty() {
            ui.ctx().output_mut(|o| o.cursor_icon = CursorIcon::Progress);
        }
    }
}
