// The Add profiles page.
use super::look::*;
use super::{asks, Page, Studio};
use crate::batch::Batch;
use crate::settings::Settings;
use eframe::egui::*;
use std::sync::mpsc::{channel, Receiver};

pub struct Form {
    pub names: String,
    pub website: String,
    pub project: String,
    pub store_url: String,
    pub extension: bool,
    pub restore: bool,
    pub sent: Option<(Batch, Receiver<()>)>, // the batch being made, and word that its profiles exist
    focus: bool,
    made: Option<Receiver<String>>, // a project being made from the form
    chrome: Option<Receiver<String>>, // a chrome.exe being looked for
}

impl Form {
    pub fn new(settings: &Settings) -> Form {
        Form {
            names: String::new(),
            website: String::new(),
            project: String::new(),
            store_url: settings.store_url.clone(),
            extension: settings.extension,
            restore: true,
            sent: None,
            focus: false,
            made: None,
            chrome: None,
        }
    }

    // Emptied once its profiles exist, unless it has been changed since.
    fn clear_if_created(&mut self) -> bool {
        let Some((batch, created)) = &self.sent else { return false };
        if created.try_recv().is_err() {
            return false;
        }
        let same = (self.names.is_empty() || self.names == batch.names)
            && self.website == batch.website
            && self.project == batch.project
            && self.store_url == batch.store_url;
        self.sent = None;
        if same {
            self.names.clear();
            self.website.clear();
            self.project.clear();
            self.store_url.clear();
            self.extension = false;
        }
        same
    }

    fn count(&self) -> usize {
        self.names.lines().filter(|l| !l.trim().is_empty()).count()
    }
}

fn label(ui: &mut Ui, words: &str) {
    ui.add_space(15.0);
    text(ui, words, semi(12.0), skin(ui).ink);
    ui.add_space(6.0);
}

fn hint(ui: &mut Ui, words: &str) {
    ui.add_space(5.0);
    soft(ui, words, 11.5);
}

impl Studio {
    pub(super) fn open_add(&mut self) {
        self.go(Page::Add);
        self.form.focus = true;
    }

    // A project made from the form is chosen for the batch straight away.
    pub(super) fn new_project(&mut self, for_batch: bool) {
        let (tell, made) = channel();
        if for_batch {
            self.form.made = Some(made);
        }
        self.run(move |core| {
            Ok(match core.new_project()? {
                None => String::new(),
                Some(project) if for_batch => {
                    let _ = tell.send(project.id);
                    format!("\"{}\" is ready, and this batch will go into it.", project.name)
                }
                Some(project) => format!("\"{}\" is ready. Drag profiles onto its bar to fill it.", project.name),
            })
        });
    }

    pub(super) fn add_page(&mut self, ui: &mut Ui) {
        if let Some(id) = self.form.made.as_ref().and_then(|m| m.try_recv().ok()) {
            self.form.project = id;
        }
        if let Some(path) = self.form.chrome.as_ref().and_then(|c| c.try_recv().ok()) {
            self.set_chrome(path);
        }
        if self.form.clear_if_created() {
            self.settings.store_url.clear();
            self.settings.extension = false;
            self.save_settings();
        }
        // Gone since it was chosen: back to no project.
        if self.view.ready && !self.view.projects.iter().any(|p| p.id == self.form.project) && !self.worker.busy() {
            self.form.project.clear();
        }
        ScrollArea::vertical().id_salt("add").auto_shrink(false).show(ui, |ui| {
            let width = (ui.available_width() - 26.0).min(980.0);
            card(ui, Margin::symmetric(24, 22)).show(ui, |ui| {
                ui.set_width(width - 50.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                self.batch_form(ui);
            });
            ui.add_space(20.0);
        });
    }

    fn batch_form(&mut self, ui: &mut Ui) {
        let skin = skin(ui);
        let full = ui.available_width();
        text(ui, "New profile batch", semi(17.0), skin.ink);
        label(ui, "Profile names, one per line");
        let id = Id::unique("names");
        let names = &mut self.form.names;
        boxed(ui, id, full, 112.0, |ui, inner| {
            ScrollArea::vertical()
                .id_salt("names")
                .show(ui, |ui| {
                    ui.add(
                        TextEdit::multiline(names)
                            .id(id)
                            .hint_text(RichText::new("Super Admin\nAdmin\nAccount Owner\nSupervisor").color(skin.soft.gamma_multiply(0.7)))
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .desired_rows(5)
                            .desired_width(inner - 8.0),
                    )
                })
                .inner
        });
        if std::mem::take(&mut self.form.focus) {
            ui.memory_mut(|m| m.request_focus(id));
        }

        label(ui, "Website for all new profiles");
        field(ui, Id::unique("website"), &mut self.form.website, "https://app.example.com", full);
        hint(
            ui,
            "Opens once, the first time each profile opens. To add one just for a profile, write  \
             Admin | https://admin.example.com . That profile opens both.",
        );

        label(ui, "Put them in a project");
        ui.horizontal(|ui| {
            self.project_picker(ui, full - 140.0);
            if btn("New project", Kind::Quiet).glyph(glyph::PLUS).height(40.0).round(12).width(132.0).show(ui).clicked() {
                self.new_project(true);
            }
        });
        let chosen = self.view.projects.iter().find(|p| p.id == self.form.project);
        hint(
            ui,
            &match chosen {
                Some(p) => {
                    format!("They are named the project's way, for example  {} , and sit in it from the start.", p.example)
                }
                None => "Or put them in a project later, by dragging them onto its bar.".into(),
            },
        );

        label(ui, "Chrome executable path");
        ui.horizontal(|ui| {
            shown_path(ui, &self.settings.chrome, full - 118.0);
            if btn("Browse...", Kind::Quiet).height(40.0).round(12).width(110.0).show(ui).clicked() {
                self.form.chrome = Some(asks::pick_chrome(self.window, ui.ctx().clone()));
            }
        });
        label(ui, "Chrome Web Store extension URL");
        let hint = "https://chromewebstore.google.com/detail/...";
        field(ui, Id::unique("store"), &mut self.form.store_url, hint, full);

        label(ui, "Options");
        check(ui, &mut self.form.extension, "Auto-add the extension to profiles in this batch");
        check(ui, &mut self.form.restore, "Open each new profile with \"Continue where you left off\"");
        // The same setting as on the Settings screen.
        if check(ui, &mut self.settings.shortcuts, "Add a desktop shortcut for each profile").changed() {
            self.save_settings();
        }

        label(ui, "More tools");
        ui.horizontal(|ui| {
            let each = (full - 16.0) / 3.0;
            let tool = |ui: &mut Ui, name: &str, icon: &str| {
                btn(name, Kind::Quiet).glyph(icon).left().size(13.0).height(40.0).round(13).width(each).show(ui).clicked()
            };
            if tool(ui, "Extensions setup", glyph::CORNERS) {
                self.over.open_extensions(&self.form);
            }
            if tool(ui, "Numbered profiles", glyph::NUMBERS) {
                self.over.open_numbered();
            }
            if tool(ui, "Open the profiles folder", glyph::FOLDER) {
                let folder = self.paths.file("Profiles");
                let _ = std::fs::create_dir_all(&folder);
                if std::process::Command::new("explorer.exe").arg(folder).spawn().is_err() {
                    self.say("The profiles folder could not be opened.");
                }
            }
        });
        ui.add_space(18.0);
        let (line, _) = ui.allocate_exact_size(vec2(full, 1.0), Sense::hover());
        ui.painter().rect_filled(line, 0, skin.line);
        ui.add_space(14.0);
        let words = match self.form.count() {
            0 => "Create profiles".to_string(),
            1 => "Create 1 profile".into(),
            n => format!("Create {n} profiles"),
        };
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if btn(&words, Kind::Main).height(40.0).size(13.0).pad(22.0).show(ui).clicked() {
                let names = self.form.names.clone();
                self.create(names);
            }
        });
    }

    pub(super) fn create(&mut self, names: String) {
        let form = &self.form;
        let batch = Batch {
            names,
            website: form.website.clone(),
            shortcuts: self.settings.shortcuts,
            restore: form.restore,
            extension: form.extension,
            store_url: form.store_url.clone(),
            project: form.project.clone(),
        };
        self.settings.extension = batch.extension;
        self.settings.store_url = batch.store_url.clone();
        self.save_settings();
        self.run_batch(batch);
    }

    pub(super) fn set_chrome(&mut self, path: String) {
        self.settings.chrome = path.clone();
        self.save_settings();
        self.run(move |core| {
            core.set_chrome(&path);
            Ok(String::new())
        });
    }

    fn project_picker(&mut self, ui: &mut Ui, width: f32) {
        let view = self.view.clone();
        let skin = skin(ui);
        let (rect, response) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
        let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response));
        let line = if open || response.has_focus() { ACCENT } else { skin.field_line };
        ui.painter().rect(rect, 13, skin.field, Stroke::new(1.0, line), StrokeKind::Inside);
        paint_glyph(ui.painter(), glyph::DOWN, rect.right_center() - vec2(20.0, 0.0), 16.0, skin.soft, 1.3);
        let at = view.projects.iter().position(|p| p.id == self.form.project);
        let face = |ui: &Ui, rect: Rect, at: Option<usize>| {
            let dot = rect.left_center() + vec2(19.0, 0.0);
            match at {
                Some(i) => ui.painter().circle_filled(dot, 5.0, project_colour(i)),
                None => ui.painter().circle_stroke(dot, 4.0, Stroke::new(2.0, IDLE)),
            };
            let words = match at {
                None => "No project".to_string(),
                Some(i) if view.projects[i].tag.is_empty() => view.projects[i].name.clone(),
                Some(i) => format!("{}   ({})", view.projects[i].name, view.projects[i].tag),
            };
            clipped(ui, ui.painter(), rect.left_center() + vec2(34.0, 0.0), &words, plain(13.0), skin.ink, rect.width() - 80.0);
            words
        };
        let named = face(ui, rect, at);
        response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("Project: {named}")));
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        Popup::menu(&response).gap(6.0).width(width).frame(menu(ui)).show(|ui| {
            ScrollArea::vertical().max_height(226.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for i in std::iter::once(None).chain((0..view.projects.len()).map(Some)) {
                    let (rect, option) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
                    if option.hovered() || option.has_focus() {
                        ui.painter().rect_filled(rect, 10, skin.button_hover);
                    }
                    let named = face(ui, rect, i);
                    option.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, i == at, &named));
                    if i == at {
                        let mark = rect.right_center() - vec2(18.0, 0.0);
                        paint_glyph(ui.painter(), glyph::CHECK, mark, 15.0, skin.accent_ink, 1.5);
                    }
                    if option.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.form.project = i.map(|i| view.projects[i].id.clone()).unwrap_or_default();
                        ui.close();
                    }
                }
            });
        });
    }
}

// A path that is chosen, not typed.
pub fn shown_path(ui: &mut Ui, path: &str, width: f32) {
    let skin = skin(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    ui.painter().rect(rect, 13, skin.field, Stroke::new(1.0, skin.field_line), StrokeKind::Inside);
    let words = if path.is_empty() { "Chrome was not found" } else { path };
    let at = rect.left_center() + vec2(14.0, 0.0);
    clipped(ui, ui.painter(), at, words, plain(13.0), skin.soft, rect.width() - 28.0);
    response.on_hover_text(words);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_form_empties_only_when_its_own_profiles_exist() {
        let sent = |typed_since: &str, created: bool| {
            let mut form = Form::new(&Settings::load(std::path::Path::new("no such file")));
            form.names = "Admin".into();
            form.website = "example.com".into();
            let batch = Batch {
                names: "Admin".into(),
                website: "example.com".into(),
                store_url: form.store_url.clone(),
                ..Default::default()
            };
            let (tell, word) = channel();
            form.sent = Some((batch, word));
            form.names += typed_since;
            if created {
                tell.send(()).unwrap();
            }
            form.clear_if_created();
            (form.names, form.website)
        };
        assert_eq!(sent("", true), (String::new(), String::new()));
        assert_eq!(sent("", false), ("Admin".into(), "example.com".into()));
        assert_eq!(sent("\nNew", true), ("Admin\nNew".into(), "example.com".into()));
    }
}
