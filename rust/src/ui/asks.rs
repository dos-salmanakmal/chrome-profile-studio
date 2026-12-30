// Everything that opens over the page: the Core's questions, and the window's
// own pop-ups.
use super::add::{shown_path, Form};
use super::look::*;
use super::Studio;
use crate::backup::EXTENSION;
use crate::core::{Answer, Ask, Buttons, Extra, PickGroup, Tone};
use crate::projects::{display_name, format_label, suggest_tag, COMMA, FORMATS};
use crate::settings::Settings;
use eframe::egui::*;
use raw_window_handle::*;
use std::num::NonZeroIsize;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

#[derive(Default)]
pub struct Over {
    page: Option<Pop>,
    // Typed or ticked so far in the Core's question on screen.
    draft: Option<Draft>,
}

enum Pop {
    Numbered { first: String, last: String },
    Site { keys: Vec<String>, project: Option<(String, String)>, parked: usize, url: String, wrong: String },
    Extensions { url: String, on: bool },
    Settings { chrome: String, shortcuts: bool, startup: bool, picking: Option<Receiver<String>> },
}

enum Draft {
    Plain, // shown, nothing typed
    Waiting, // a Windows file window is open for it
    Name { name: String, tag: String, tag_typed: bool, format: String },
    Project { chosen: Option<usize>, new: bool },
    Typed(String),
    Ticks(Vec<Vec<bool>>, bool), // the profiles, and the one under them
    Drop,
    Failed,
}

// Asking Windows for a file needs the window it belongs to.
struct Owner(isize);

impl HasWindowHandle for Owner {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(handle).into()) })
    }
}

impl HasDisplayHandle for Owner {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

// On its own thread, so the window behind it goes on drawing.
fn file_window(
    owner: isize,
    ctx: Context,
    ask: impl FnOnce(rfd::FileDialog) -> Option<PathBuf> + Send + 'static,
    then: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    std::thread::spawn(move || {
        then(ask(rfd::FileDialog::new().set_parent(&Owner(owner))));
        ctx.request_repaint();
    });
}

pub fn pick_chrome(owner: isize, ctx: Context) -> Receiver<String> {
    let (tell, picked) = channel();
    let ask = |d: rfd::FileDialog| d.set_title("Select Google Chrome").add_filter("Applications", &["exe"]).pick_file();
    file_window(owner, ctx, ask, move |path| {
        if let Some(path) = path {
            let _ = tell.send(path.to_string_lossy().into_owned());
        }
    });
    picked
}

fn answer_with(reply: Sender<Answer>) -> impl FnOnce(Option<PathBuf>) + Send + 'static {
    move |path| {
        let _ = reply.send(path.map(Answer::Path).unwrap_or(Answer::No));
    }
}

impl Over {
    pub fn open_settings(&mut self, settings: &Settings) {
        self.page = Some(Pop::Settings {
            chrome: settings.chrome.clone(),
            shortcuts: settings.shortcuts,
            startup: settings.start_with_windows,
            picking: None,
        });
    }

    pub fn open_extensions(&mut self, form: &Form) {
        self.page = Some(Pop::Extensions { url: form.store_url.clone(), on: form.extension });
    }

    pub fn open_numbered(&mut self) {
        self.page = Some(Pop::Numbered { first: "101".into(), last: "120".into() });
    }

    pub fn open_site(&mut self, keys: Vec<String>, project: Option<(String, String)>, parked: usize) {
        self.page = Some(Pop::Site { keys, project, parked, url: String::new(), wrong: String::new() });
    }
}

// A pop-up in the middle of the window. True when it was dismissed by Escape
// or a click beside it.
fn pop(ctx: &Context, name: &str, width: f32, add: impl FnOnce(&mut Ui)) -> bool {
    let dark = ctx.theme() == Theme::Dark;
    let skin = if dark { &DARK } else { &LIGHT };
    let frame = Frame::new()
        .fill(skin.card)
        .corner_radius(22)
        .inner_margin(24)
        .stroke(Stroke::new(1.0, skin.card_line))
        .shadow(Shadow { offset: [0, 20], blur: 50, spread: 0, color: Color32::from_black_alpha(60) });
    let room = ctx.content_rect().height() - 80.0;
    let shown = Modal::new(Id::unique(("pop", name)))
        .backdrop_color(Color32::from_rgba_unmultiplied(40, 44, 56, 80))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.set_max_height(room);
            ui.spacing_mut().item_spacing.y = 0.0;
            ScrollArea::vertical().max_height(room).show(ui, |ui| add(ui));
        });
    shown.should_close()
}

fn heading(ui: &mut Ui, words: &str, more: &str) {
    text(ui, words, semi(16.0), skin(ui).ink);
    if !more.is_empty() {
        ui.add_space(6.0);
        soft(ui, more, 12.5);
    }
}

fn label(ui: &mut Ui, words: &str) {
    ui.add_space(14.0);
    text(ui, words, semi(12.0), skin(ui).soft);
    ui.add_space(6.0);
}

// The buttons at the foot, the one that does it last. Returns (yes, no).
fn foot(ui: &mut Ui, yes: &str, no: Option<&str>, kind: Kind, on: bool) -> (bool, bool) {
    ui.add_space(20.0);
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        let done = btn(yes, kind).height(36.0).size(12.5).pad(18.0).on(on).show(ui).clicked();
        (done, no.is_some_and(|no| btn(no, Kind::Quiet).height(36.0).size(12.5).pad(16.0).show(ui).clicked()))
    })
    .inner
}

// The keyboard goes to this box while nothing else has it.
fn type_here(ui: &Ui, id: Id) {
    if ui.memory(|m| m.focused().is_none()) {
        ui.memory_mut(|m| m.request_focus(id));
    }
}

fn enter(ui: &Ui) -> bool {
    ui.input(|i| i.key_pressed(Key::Enter))
}

impl Studio {
    pub(super) fn overlays(&mut self, ctx: &Context) {
        self.pop_up(ctx);
        self.progress(ctx);
        self.question(ctx);
    }

    // ------------------------------------------------- the window's own --
    fn pop_up(&mut self, ctx: &Context) {
        let Some(mut page) = self.over.page.take() else { return };
        let mut close = false;
        let dismissed = match &mut page {
            Pop::Numbered { first, last } => pop(ctx, "numbered", 420.0, |ui| {
                heading(
                    ui,
                    "Numbered profiles",
                    "Creates profiles named by number. They appear in Chrome's profile panel like any other profile, and \
                     use the website and options from this page. Up to 50 at a time, because the panel is how you pick \
                     between them.",
                );
                label(ui, "First number");
                field(ui, Id::unique("first number"), first, "", ui.available_width());
                label(ui, "Last number");
                field(ui, Id::unique("last number"), last, "", ui.available_width());
                let range = first.trim().parse::<u32>().ok().zip(last.trim().parse::<u32>().ok());
                let count = range.and_then(|(a, b)| b.checked_sub(a)).map(|n| n + 1).filter(|n| *n <= 50);
                ui.add_space(12.0);
                soft(ui, count.map_or("Enter a range of up to 50".into(), |n| format!("{n} profiles")), 12.0);
                let yes = count.map_or("Create numbered profiles".into(), |n| format!("Create {n} numbered profiles"));
                let (yes, no) = foot(ui, &yes, Some("Cancel"), Kind::Main, count.is_some());
                close = yes || no;
                if let (true, Some((a, b))) = (yes, range) {
                    self.create((a..=b).map(|n| n.to_string()).collect::<Vec<_>>().join("\n"));
                }
            }),
            Pop::Site { keys, project, parked, url, wrong } => pop(ctx, "site", 420.0, |ui| {
                let count = if keys.len() == 1 { "1 profile".into() } else { format!("{} profiles", keys.len()) };
                let of = project.as_ref().map(|(_, name)| format!(" of \"{name}\"")).unwrap_or_default();
                let skipped = match parked {
                    0 => String::new(),
                    1 => " 1 parked profile is skipped.".into(),
                    n => format!(" {n} parked profiles are skipped."),
                };
                let note = format!("Opens as a new tab in {count}{of}. Their other tabs stay as they are.{skipped}");
                heading(ui, "Open website", &note);
                label(ui, "Website");
                let id = Id::unique("site url");
                field(ui, id, url, "https://example.com", ui.available_width());
                type_here(ui, id);
                ui.add_space(6.0);
                text(ui, wrong.as_str(), plain(12.0), skin(ui).danger);
                let entered = enter(ui);
                let (yes, no) = foot(ui, "Open website", Some("Cancel"), Kind::Main, true);
                close = no;
                if yes || entered {
                    *wrong = crate::data::website_problem(url).into();
                    if wrong.is_empty() {
                        close = true;
                        let (keys, url) = (std::mem::take(keys), std::mem::take(url));
                        let project = project.take().map(|(id, _)| id).unwrap_or_default();
                        self.list.ticks.clear();
                        self.run(move |core| core.open_site_in(&keys, &project, &url));
                    } else {
                        ui.memory_mut(|m| m.request_focus(id));
                    }
                }
            }),
            Pop::Extensions { url, on } => pop(ctx, "extensions", 440.0, |ui| {
                heading(
                    ui,
                    "Extensions setup",
                    "Paste a Chrome Web Store address. New profiles in a batch can have it added for them while they are \
                     being made.",
                );
                label(ui, "Chrome Web Store URL");
                let hint = "https://chromewebstore.google.com/detail/...";
                field(ui, Id::unique("setup url"), url, hint, ui.available_width());
                label(ui, "Behaviour");
                check(ui, on, "Auto-add it to every profile in a new batch");
                let (yes, no) = foot(ui, "Save", Some("Cancel"), Kind::Main, true);
                close = yes || no;
                if yes {
                    self.form.store_url = url.trim().into();
                    self.form.extension = *on;
                    self.settings.store_url = self.form.store_url.clone();
                    self.settings.extension = *on;
                    self.save_settings();
                    self.say(if *on {
                        "Extension auto-install enabled for new profiles"
                    } else {
                        "Extension auto-install is off"
                    });
                }
            }),
            Pop::Settings { chrome, shortcuts, startup, picking } => {
                if let Some(path) = picking.as_ref().and_then(|p| p.try_recv().ok()) {
                    *chrome = path;
                }
                pop(ctx, "settings", 460.0, |ui| {
                    let about = "Where Chrome lives on this computer, and what a new batch does by default.";
                    heading(ui, "Settings", about);
                    label(ui, "Chrome executable");
                    ui.horizontal(|ui| {
                        shown_path(ui, chrome, ui.available_width() - 108.0);
                        if btn("Browse...", Kind::Quiet).height(40.0).round(12).width(100.0).show(ui).clicked() {
                            *picking = Some(pick_chrome(self.window, ui.ctx().clone()));
                        }
                    });
                    label(ui, "Defaults");
                    check(ui, shortcuts, "Add a desktop shortcut for each new profile");
                    let words = "Start with Windows, in the notification area, so taskbar pictures work from the moment \
                                 you sign in";
                    check(ui, startup, words);
                    label(ui, "Backup");
                    let about = "One file with every profile, project and setting. On a new computer, restore that one \
                                 file and everything is back.";
                    soft(ui, about, 12.5);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if btn("Back up...", Kind::Quiet).height(34.0).show(ui).clicked() {
                            close = true;
                            self.run(crate::core::Core::backup_profiles);
                        }
                        if btn("Restore...", Kind::Quiet).height(34.0).show(ui).clicked() {
                            close = true;
                            let (tell, settings) = channel();
                            self.restored = Some(settings);
                            self.run(move |core| {
                                core.restore_backup(|settings| {
                                    let _ = tell.send(settings);
                                })
                            });
                        }
                    });
                    label(ui, "Policy");
                    let about = "If an extension was ever force-added by this app, this takes that rule back out of Chrome.";
                    soft(ui, about, 12.5);
                    ui.add_space(8.0);
                    if btn("Remove the install policy", Kind::Quiet).height(34.0).show(ui).clicked() {
                        let (title, body) = if crate::settings::remove_policy() {
                            (
                                "Legacy extension policy removed",
                                "The app's force-install policy is removed. Restart Chrome; an extension already in your \
                                 profiles may remain, but you can then remove it in chrome://extensions.",
                            )
                        } else {
                            ("No app policy found", "Chrome Profile Studio has no legacy extension policy to remove.")
                        };
                        self.worker.show(title, body, Buttons::Ok, Tone::Info);
                    }
                    let (yes, no) = foot(ui, "Save", Some("Cancel"), Kind::Main, true);
                    close |= yes || no;
                    if yes {
                        self.settings.shortcuts = *shortcuts;
                        if self.settings.start_with_windows != *startup {
                            self.set_startup(*startup);
                        }
                        self.say("Settings saved");
                        self.set_chrome(chrome.clone());
                    }
                })
            }
        };
        // A question over this one keeps its Escape to itself.
        let covered = !self.worker.shown().asks.is_empty();
        if !close && (!dismissed || covered) && self.over.page.is_none() {
            self.over.page = Some(page);
        }
    }

    fn progress(&mut self, ctx: &Context) {
        let Some((title, line, part)) = self.worker.shown().progress.clone() else { return };
        pop(ctx, "progress", 380.0, |ui| {
            heading(ui, &title, "");
            ui.add_space(12.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
            clipped(ui, ui.painter(), rect.left_center(), &line, plain(12.5), skin(ui).soft, rect.width());
            ui.add_space(10.0);
            let (rect, bar) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
            bar.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, format!("{part}%")));
            ui.painter().rect_filled(rect, 4, skin(ui).line);
            let done = rect.with_max_x(rect.left() + rect.width() * part.min(100) as f32 / 100.0);
            ui.painter().rect_filled(done, 4, ACCENT);
            if foot(ui, "Cancel", None, Kind::Quiet, true).0 {
                self.worker.stop();
            }
        });
    }

    // ---------------------------------------------------- the Core's questions --
    fn question(&mut self, ctx: &Context) {
        let Some((ask, reply)) = self.worker.shown().asks.front().map(|(ask, reply)| (ask.clone(), reply.clone())) else {
            self.over.draft = None;
            return;
        };
        let mut draft = self.over.draft.take().unwrap_or(match &ask {
            Ask::ProjectName { editing, .. } => {
                let (name, tag, format) = match editing {
                    Some(p) => (p.name.clone(), p.tag.clone(), p.format.clone()),
                    None => (String::new(), String::new(), COMMA.into()),
                };
                let tag_typed = !tag.is_empty();
                Draft::Name { name, tag, tag_typed, format }
            }
            Ask::ChooseProject { projects, .. } => {
                Draft::Project { chosen: (projects.len() == 1).then_some(0), new: projects.is_empty() }
            }
            Ask::TypeName { .. } => Draft::Typed(String::new()),
            Ask::ChooseProfiles { groups, extra, .. } => {
                let on = match extra {
                    Extra::None => false,
                    Extra::LeaveDocs => self.settings.leave_docs,
                    Extra::Settings(on) => *on,
                };
                Draft::Ticks(groups.iter().map(|g| vec![g.on; g.rows.len()]).collect(), on)
            }
            Ask::OpenBackup => Draft::Drop,
            _ => Draft::Plain,
        });
        let mut answer: Option<Answer> = None;
        match (&ask, &mut draft) {
            // Windows' own file windows answer for themselves.
            (Ask::Picture { title, start_in }, Draft::Plain) => {
                let (title, start_in) = (title.clone(), start_in.clone());
                let ask = move |mut d: rfd::FileDialog| {
                    if let Some(folder) = start_in {
                        d = d.set_directory(folder);
                    }
                    d.set_title(title).add_filter("Pictures", &["png", "ico", "jpg", "jpeg", "bmp"]).pick_file()
                };
                self.file_answer(ctx, ask, reply);
                draft = Draft::Waiting;
            }
            (Ask::SaveBackup { file_name }, Draft::Plain) => {
                let file_name = file_name.clone();
                let ask = move |d: rfd::FileDialog| {
                    d.set_title("Save the backup")
                        .set_file_name(file_name)
                        .add_filter("Chrome Profile Studio backup", &[&EXTENSION[1..]])
                        .save_file()
                        .map(|p| if p.extension().is_none() { p.with_extension(&EXTENSION[1..]) } else { p })
                };
                self.file_answer(ctx, ask, reply);
                draft = Draft::Waiting;
            }
            (_, Draft::Waiting) => {}
            (Ask::Message { title, body, buttons, tone }, _) => {
                let closed = pop(ctx, "message", 430.0, |ui| answer = message(ui, title, body, *buttons, *tone));
                if closed {
                    answer = Some(Answer::No);
                }
            }
            (Ask::ProjectName { title, taken, .. }, Draft::Name { name, tag, tag_typed, format }) => {
                let closed = pop(ctx, "project name", 430.0, |ui| {
                    answer = name_project(ui, title, taken, name, tag, tag_typed, format);
                });
                if closed {
                    answer = Some(Answer::No);
                }
            }
            (Ask::ChooseProject { count, projects }, Draft::Project { chosen, new }) => {
                let closed = pop(ctx, "choose project", 400.0, |ui| {
                    let title = if *count == 1 {
                        "Where should this profile go?".into()
                    } else {
                        format!("Where should these {count} profiles go?")
                    };
                    heading(ui, &title, "");
                    ui.add_space(12.0);
                    ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for (i, project) in projects.iter().enumerate() {
                            if option(ui, &project.name, &project.tag, Some(project_colour(i)), !*new && *chosen == Some(i)) {
                                (*chosen, *new) = (Some(i), false);
                            }
                        }
                        if option(ui, "Make a new project", "", None, *new) {
                            *new = true;
                        }
                    });
                    let (yes, no) = foot(ui, "Continue", Some("Cancel"), Kind::Main, *new || chosen.is_some());
                    if no {
                        answer = Some(Answer::No);
                    } else if yes || (enter(ui) && (*new || chosen.is_some())) {
                        answer = Some(match chosen.filter(|_| !*new) {
                            Some(i) => Answer::Project(projects[i].id.clone()),
                            None => Answer::NewProject,
                        });
                    }
                });
                if closed {
                    answer = Some(Answer::No);
                }
            }
            (Ask::TypeName { name, size }, Draft::Typed(typed)) => {
                let closed = pop(ctx, "type name", 430.0, |ui| {
                    text(ui, "This cannot be undone", semi(16.0), skin(ui).danger);
                    ui.add_space(8.0);
                    soft(
                        ui,
                        format!(
                            "\"{name}\" and everything in it - {size} of tabs, cookies, logins, bookmarks and history - \
                             will be erased from this computer.\n\nThere is no copy anywhere else. Nothing can bring it \
                             back."
                        ),
                        12.5,
                    );
                    label(ui, "Type the profile's name to confirm:");
                    let id = Id::unique("type name");
                    field(ui, id, typed, "", ui.available_width());
                    type_here(ui, id);
                    let (yes, no) = foot(ui, "Delete forever", Some("Keep it"), Kind::Danger, typed.trim() == name.trim());
                    if yes || no {
                        answer = Some(if yes { Answer::Yes } else { Answer::No });
                    }
                });
                if closed {
                    answer = Some(Answer::No);
                }
            }
            (Ask::ChooseProfiles { title, hint, groups, ok, extra }, Draft::Ticks(ticks, on)) => {
                let closed = pop(ctx, "choose profiles", 500.0, |ui| {
                    answer = choose_profiles(ui, title, hint, groups, ok, ticks, *extra, on);
                });
                if *extra == Extra::LeaveDocs && *on != self.settings.leave_docs {
                    self.settings.leave_docs = *on;
                    self.save_settings();
                }
                if closed {
                    answer = Some(Answer::No);
                }
            }
            (Ask::OpenBackup, Draft::Drop) => {
                let mut browse = false;
                let closed = pop(ctx, "open backup", 440.0, |ui| {
                    heading(ui, "Restore from a backup", "");
                    ui.add_space(14.0);
                    let (rect, zone) = ui.allocate_exact_size(vec2(ui.available_width(), 200.0), Sense::click());
                    zone.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Choose a backup file"));
                    let over = zone.hovered() || ui.input(|i| !i.raw.hovered_files.is_empty());
                    let skin = skin(ui);
                    ui.painter().rect_filled(rect, 16, if over { skin.picked } else { skin.bar });
                    let edge = rect.shrink(5.0);
                    let edge =
                        [edge.left_top(), edge.right_top(), edge.right_bottom(), edge.left_bottom(), edge.left_top()];
                    ui.painter().extend(Shape::dashed_line(&edge, Stroke::new(1.5, ACCENT), 7.0, 5.0));
                    let at = rect.center();
                    let words = "Drop your backup file here";
                    ui.painter().text(at - vec2(0.0, 12.0), Align2::CENTER_CENTER, words, semi(15.0), skin.ink);
                    let words = "or click to choose it";
                    ui.painter().text(at + vec2(0.0, 14.0), Align2::CENTER_CENTER, words, plain(12.5), skin.soft);
                    browse = zone.on_hover_cursor(CursorIcon::PointingHand).clicked();
                    let (yes, no) = foot(ui, "Choose file...", Some("Cancel"), Kind::Main, true);
                    browse |= yes;
                    if no {
                        answer = Some(Answer::No);
                    }
                });
                let dropped = ctx.input(|i| match &i.raw.dropped_files[..] {
                    [one] => Some(one.path().to_path_buf()).filter(|p| p.is_file()),
                    _ => None,
                });
                if let Some(path) = dropped {
                    answer = Some(Answer::Path(path));
                } else if browse {
                    let ask = |d: rfd::FileDialog| {
                        d.set_title("Choose a backup file")
                            .add_filter("Chrome Profile Studio backup", &[&EXTENSION[1..]])
                            .add_filter("All files", &["*"])
                            .pick_file()
                    };
                    self.file_answer(ctx, ask, reply);
                    draft = Draft::Waiting;
                } else if closed {
                    answer = Some(Answer::No);
                }
            }
            _ => draft = Draft::Failed,
        }
        if matches!(draft, Draft::Failed) {
            answer = Some(Answer::No);
        }
        if let Some(answer) = answer {
            // Taken off first: the next question may arrive at once.
            let taken = self.worker.shown().asks.pop_front();
            if let Some((_, reply)) = taken {
                let _ = reply.send(answer);
            }
            ctx.request_repaint();
        } else {
            self.over.draft = Some(draft);
        }
    }

    // Hands the question to a Windows file window, and takes it off the list
    // once that is answered.
    fn file_answer(
        &self,
        ctx: &Context,
        ask: impl FnOnce(rfd::FileDialog) -> Option<PathBuf> + Send + 'static,
        reply: Sender<Answer>,
    ) {
        let done = self.worker.question_done();
        let answer = answer_with(reply);
        file_window(self.window, ctx.clone(), ask, move |path| {
            done();
            answer(path);
        });
    }
}

fn message(ui: &mut Ui, title: &str, body: &str, buttons: Buttons, tone: Tone) -> Option<Answer> {
    let skin = skin(ui);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
        let colour = if tone == Tone::Warning { PARKED } else { ACCENT };
        ui.painter().circle_filled(rect.center(), 10.0, colour);
        let mark = match tone {
            Tone::Question => "?",
            Tone::Info => "i",
            Tone::Warning => "!",
        };
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, mark, semi(13.0), Color32::WHITE);
        text(ui, title, semi(16.0), skin.ink);
    });
    ui.add_space(12.0);
    ui.add(Label::new(RichText::new(body).font(plain(13.0)).color(skin.ink)).wrap().selectable(true));
    let (yes, no) = match buttons {
        Buttons::Ok => foot(ui, "OK", None, Kind::Main, true),
        Buttons::OkCancel => foot(ui, "OK", Some("Cancel"), Kind::Main, true),
        Buttons::YesNo => foot(ui, "Yes", Some("No"), Kind::Main, true),
    };
    // Enter says yes, unless a button has the keyboard: then it presses that.
    let entered = enter(ui) && ui.memory(|m| m.focused().is_none());
    if yes || entered {
        Some(Answer::Yes)
    } else {
        no.then_some(Answer::No)
    }
}

fn name_project(
    ui: &mut Ui,
    title: &str,
    taken: &[String],
    name: &mut String,
    tag: &mut String,
    tag_typed: &mut bool,
    format: &mut String,
) -> Option<Answer> {
    let skin = skin(ui);
    heading(ui, title, "Something like \"Cleaning app testing\".");
    label(ui, "Name");
    let id = Id::unique("project name");
    type_here(ui, id);
    if field(ui, id, name, "", ui.available_width()).changed() {
        if !*tag_typed {
            *tag = suggest_tag(name);
        }
    }
    let clash = taken.iter().any(|had| crate::util::same_text(had.trim(), name.trim()));
    if clash {
        ui.add_space(5.0);
        text(ui, "A project with this name already exists. Two are easy to mix up.", plain(12.0), skin.danger);
    }
    label(ui, "Short tag");
    if field(ui, Id::unique("project tag"), tag, "", 180.0).changed() {
        *tag_typed = true;
    }
    label(ui, "How profiles are named");
    for choice in FORMATS {
        if option(ui, format_label(choice), "", None, format == choice) {
            *format = choice.into();
        }
    }
    ui.add_space(14.0);
    soft(ui, "A profile called Admin would read:", 12.0);
    ui.add_space(3.0);
    text(ui, display_name(tag.trim(), "Admin", format), semi(15.0), skin.accent_ink);
    let ready = !name.trim().is_empty();
    let (yes, no) = foot(ui, if clash { "Use this name anyway" } else { "Save" }, Some("Cancel"), Kind::Main, ready);
    if no {
        return Some(Answer::No);
    }
    // Enter alone does not settle for a name that is already used.
    (yes || (ready && !clash && enter(ui))).then(|| Answer::Named {
        name: name.trim().into(),
        tag: tag.trim().into(),
        format: format.clone(),
    })
}

fn choose_profiles(
    ui: &mut Ui,
    title: &str,
    hint: &str,
    groups: &[PickGroup],
    ok: &str,
    ticks: &mut [Vec<bool>],
    extra: Extra,
    on: &mut bool,
) -> Option<Answer> {
    heading(ui, title, hint);
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        for (words, on) in [("Select all", true), ("Select none", false)] {
            if btn(words, Kind::Quiet).height(28.0).show(ui).clicked() {
                ticks.iter_mut().flatten().for_each(|t| *t = on);
            }
        }
    });
    ui.add_space(10.0);
    let skin = skin(ui);
    Frame::new().stroke(Stroke::new(1.0, skin.line)).corner_radius(14).inner_margin(12).show(ui, |ui| {
        ScrollArea::vertical().max_height(330.0).auto_shrink([false, true]).show(ui, |ui| {
            for (group, ticks) in groups.iter().zip(ticks.iter_mut()) {
                let mut all = ticks.iter().all(|t| *t);
                if check(ui, &mut all, &format!("{}  ({})", group.name, group.rows.len())).changed() {
                    ticks.fill(all);
                }
                for (row, tick) in group.rows.iter().zip(ticks.iter_mut()) {
                    ui.horizontal(|ui| {
                        ui.add_space(26.0);
                        let words = if row.parked { format!("{}   - parked", row.name) } else { row.name.clone() };
                        check(ui, tick, &words);
                    });
                }
                ui.add_space(6.0);
            }
        });
    });
    let extra = match extra {
        Extra::None => None,
        Extra::LeaveDocs => Some((
            "Smaller file: leave out pictures Google Docs saved for offline use",
            "Docs can download them again. One added offline and never synced would be missing.",
        )),
        Extra::Settings(_) => Some((
            "Bring back the app's settings too",
            "Shortcuts, extension and start-up choices replace the ones on this computer.",
        )),
    };
    if let Some((words, about)) = extra {
        ui.add_space(12.0);
        check(ui, on, words);
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            soft(ui, about, 11.5);
        });
    }
    let picked = ticks.iter().flatten().filter(|t| **t).count();
    let (yes, no) = foot(ui, ok, Some("Cancel"), Kind::Main, picked > 0);
    if no {
        return Some(Answer::No);
    }
    yes.then(|| {
        let rows = groups.iter().zip(ticks.iter()).flat_map(|(g, t)| g.rows.iter().zip(t));
        let items = rows.filter(|(_, on)| **on).map(|(row, _)| row.item).collect();
        Answer::Picked { items, extra: *on }
    })
}

// One of a few choices, with a round mark.
fn option(ui: &mut Ui, words: &str, tag: &str, colour: Option<Color32>, on: bool) -> bool {
    let skin = skin(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, words));
    if on || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 10, if on { skin.picked } else { skin.button_hover });
    }
    let dot = rect.left_center() + vec2(18.0, 0.0);
    ui.painter().circle_stroke(dot, 7.0, Stroke::new(1.5, if on { ACCENT } else { IDLE }));
    if on {
        ui.painter().circle_filled(dot, 4.0, ACCENT);
    }
    let mut x = rect.left() + 34.0;
    if let Some(colour) = colour {
        ui.painter().circle_filled(pos2(x + 5.0, rect.center().y), 5.0, colour);
        x += 18.0;
    }
    let shown = if tag.is_empty() { words.to_string() } else { format!("{words}   ({tag})") };
    clipped(ui, ui.painter(), pos2(x, rect.center().y), &shown, plain(13.0), skin.ink, rect.right() - x - 10.0);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
