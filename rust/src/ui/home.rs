// Home: the four figures, the map, the list of profiles and the icons in use.
use super::look::*;
use super::{Page, Studio};
use crate::view::{Group, Parked, Picture, Row, Thumb};
use eframe::egui::*;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Default)]
pub struct List {
    pub ticks: HashSet<String>,
    pub search: String,
    shut: HashSet<String>,
    editing: Option<(String, String)>, // the key and the name being typed
    find: Option<String>, // the project to scroll to, "" for the top
}

// What is being dragged onto a project's bar.
#[derive(Clone)]
pub struct Dragged {
    key: String,
    parked: bool,
    in_project: bool,
    name: String,
}

const ROW: f32 = 56.0;
const PAD: f32 = 18.0;
const ELBOW: f32 = 61.0;

// Where a row stands under its project: the line's colour, and whether it is
// the last one.
type Branch = Option<(Color32, bool)>;

fn holds(words: &str, wanted: &str) -> bool {
    words.to_lowercase().contains(wanted)
}

impl Studio {
    pub(super) fn home(&mut self, ui: &mut Ui) {
        let source = scroll_area::ScrollSource { drag: scroll_area::DragScroll::Never, ..Default::default() };
        ScrollArea::vertical().id_salt("home").auto_shrink(false).scroll_source(source).show(ui, |ui| {
            let width = (ui.available_width() - 26.0).max(600.0);
            ui.set_max_width(width);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            self.scroll_while_dragging(ui);
            self.figures(ui, width);
            ui.add_space(16.0);
            self.map_card(ui, width);
            ui.add_space(16.0);
            ui.horizontal_top(|ui| {
                let list = ((width - 16.0) * 0.73).floor();
                ui.allocate_ui_with_layout(vec2(list, 0.0), Layout::top_down(Align::Min), |ui| self.list_card(ui, list));
                ui.add_space(16.0);
                let icons = width - 16.0 - list;
                ui.allocate_ui_with_layout(vec2(icons, 0.0), Layout::top_down(Align::Min), |ui| self.icons_card(ui));
            });
            ui.add_space(20.0);
        });
        self.drag_label(ui.ctx());
    }

    fn scroll_while_dragging(&self, ui: &Ui) {
        if DragAndDrop::payload::<Dragged>(ui.ctx()).is_none() {
            return;
        }
        let (Some(at), page) = (ui.ctx().pointer_latest_pos(), ui.clip_rect()) else { return };
        let push = if at.y < page.top() + 50.0 {
            10.0
        } else if at.y > page.bottom() - 50.0 {
            -10.0
        } else {
            return;
        };
        ui.scroll_with_delta(vec2(0.0, push));
        ui.request_repaint();
    }

    fn drag_label(&self, ctx: &Context) {
        let (Some(what), Some(at)) = (DragAndDrop::payload::<Dragged>(ctx), ctx.pointer_latest_pos()) else { return };
        let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("dragged")));
        let galley = painter.layout_no_wrap(what.name.clone(), semi(12.5), Color32::WHITE);
        let rect = Rect::from_min_size(at + vec2(14.0, 10.0), galley.size() + vec2(24.0, 12.0));
        painter.rect_filled(rect, 14, LIGHT.main);
        painter.galley(rect.min + vec2(12.0, 6.0), galley, Color32::WHITE);
    }

    // -------------------------------------------------------- four figures --
    fn figures(&mut self, ui: &mut Ui, width: f32) {
        let view = self.view.clone();
        let worn = view.profiles.iter().filter(|p| p.picture == Picture::On).count();
        let closed = view.projects.iter().filter(|p| p.members.is_empty() && !p.parked.is_empty()).count();
        let cards = [
            ("PROFILES", view.profiles.len().to_string(), format!("{worn} with a picture"), None),
            (
                "PROJECTS",
                view.projects.len().to_string(),
                if closed == 0 { "none parked".into() } else { format!("{closed} parked") },
                None,
            ),
            (
                "PICTURE SLOTS",
                format!("{} of {}", view.slots_used, crate::avatar::COUNT),
                format!("{} free", view.slots_free),
                None,
            ),
            (
                "COPIES KEPT",
                view.kept_total.clone(),
                format!("{} on the Deleted page", view.deleted.len()),
                Some(Page::Deleted),
            ),
        ];
        let skin = skin(ui);
        ui.horizontal(|ui| {
            let each = (width - 3.0 * 16.0) / 4.0;
            for (i, (label, value, note, page)) in cards.into_iter().enumerate() {
                if i > 0 {
                    ui.add_space(16.0);
                }
                let sense = if page.is_some() { Sense::click() } else { Sense::hover() };
                let (rect, response) = ui.allocate_exact_size(vec2(each, 92.0), sense);
                let fill = if page.is_some() && response.hovered() { skin.hover } else { skin.card };
                let painter = ui.painter();
                painter.rect(rect, 22, fill, Stroke::new(1.0, skin.card_line), StrokeKind::Inside);
                let at = rect.min + vec2(18.0, 13.0);
                painter.text(at, Align2::LEFT_TOP, label, semi(11.0), skin.soft);
                painter.text(at + vec2(0.0, 14.0), Align2::LEFT_TOP, value, semi(27.0), skin.ink);
                painter.text(at + vec2(0.0, 51.0), Align2::LEFT_TOP, note, plain(11.0), skin.soft);
                if let Some(page) = page {
                    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Deleted profiles"));
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.go(page);
                    }
                }
            }
        });
    }

    fn icons_card(&mut self, ui: &mut Ui) {
        let view = self.view.clone();
        let skin = skin(ui);
        card(ui, Margin::symmetric(22, 20)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            text(ui, "Icons in use", semi(17.0), skin.ink);
            ui.add_space(12.0);
            for slot in &view.slots {
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                let y = rect.center().y;
                let painter = ui.painter();
                let number = pos2(rect.left(), y);
                painter.text(number, Align2::LEFT_CENTER, slot.slot, semi(12.0), skin.soft);
                self.art.paint(painter, &slot.thumb, pos2(rect.left() + 38.0, y), 20.0, false);
                let at = pos2(rect.left() + 56.0, y);
                let used = clipped(ui, painter, at, &slot.wearers, plain(12.0), skin.ink, rect.right() - at.x);
                if used + 4.0 > rect.right() - at.x {
                    response.on_hover_text(&slot.wearers);
                }
            }
            if view.slots.is_empty() {
                soft(ui, "No custom pictures yet. Point at a profile and choose the picture button.", 12.0);
            }
            ui.add_space(8.0);
            let used = view.slots_used;
            let line = format!("{used} of {} icons in use  -  {} free", crate::avatar::COUNT, view.slots_free);
            soft(ui, line, 12.0);
        });
    }

    // ------------------------------------------------------------ the list --
    pub(super) fn show_group(&mut self, id: &str) {
        self.list.shut.remove(id);
        self.list.find = Some(id.into());
    }

    fn list_card(&mut self, ui: &mut Ui, width: f32) {
        let view = self.view.clone();
        let skin = skin(ui);
        card(ui, Margin::ZERO).show(ui, |ui| {
            ui.set_width(width - 2.0);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let top = ui.next_widget_position().y;
            self.toolbar(ui);
            self.table_head(ui);
            let Dragging { from_project } = dragging(ui.ctx());
            if from_project {
                self.drop_out(ui);
            }
            if self.list.find.as_deref() == Some("") {
                ui.scroll_to_rect(Rect::from_min_size(pos2(ui.min_rect().left(), top), vec2(10.0, 10.0)), Some(Align::Min));
                self.list.find = None;
            }
            let wanted = self.list.search.trim().to_lowercase();
            let mut any = false;
            // Profiles in no project come first, as plain rows.
            for row in view.profiles.iter().filter(|p| p.project.is_none()) {
                if holds(&row.name, &wanted) || holds(&row.site, &wanted) {
                    own(ui, &row.key, |ui| self.row(ui, row, None));
                    any = true;
                }
            }
            for entry in view.parked.iter().filter(|p| holds(&p.name, &wanted)) {
                own(ui, &entry.id, |ui| self.parked_row(ui, entry, None, None));
                any = true;
            }
            for (i, group) in view.projects.iter().enumerate() {
                let whole = holds(&group.name, &wanted);
                let members: Vec<&Row> = group
                    .members
                    .iter()
                    .map(|at| &view.profiles[*at])
                    .filter(|p| whole || holds(&p.name, &wanted) || holds(&p.site, &wanted))
                    .collect();
                let parked: Vec<&Parked> = group.parked.iter().filter(|p| whole || holds(&p.name, &wanted)).collect();
                if members.is_empty() && parked.is_empty() && !whole {
                    continue;
                }
                any = true;
                own(ui, ("project", &group.id), |ui| self.project_bar(ui, i, group));
                if self.list.shut.contains(&group.id) {
                    continue;
                }
                let (colour, total) = (project_colour(i), members.len() + parked.len());
                for (n, row) in members.iter().enumerate() {
                    own(ui, &row.key, |ui| self.row(ui, row, Some((colour, n + 1 == total))));
                }
                for (n, entry) in parked.iter().enumerate() {
                    own(ui, &entry.id, |ui| self.parked_row(ui, entry, Some(&group.id), Some((colour, members.len() + n + 1 == total))));
                }
                if total == 0 {
                    let words = "Nothing in this project yet. Drag profiles onto its bar, or tick them and choose \
                                 Project, Put in a project.";
                    Frame::new().inner_margin(Margin { left: 52, right: 18, top: 13, bottom: 13 }).show(ui, |ui| {
                        soft(ui, words, 12.0);
                    });
                }
            }
            if !any {
                let (icon, words) = match (view.ready, wanted.is_empty()) {
                    (false, _) => (glyph::REFRESH, "Reading Chrome..."),
                    (_, true) => (glyph::PERSON, "No Chrome profiles yet. Choose + Add profile to make some."),
                    _ => (glyph::SEARCH, "No profile matches that."),
                };
                blank(ui, icon, words);
            }
            ui.add_space(10.0);
            let _ = skin;
        });
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let skin = skin(ui);
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
        ui.painter().hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, skin.line));
        let mut ui = ui.new_child(
            UiBuilder::new().max_rect(bar.shrink2(vec2(PAD, 0.0))).layout(Layout::left_to_right(Align::Center)),
        );
        let ui = &mut ui;
        // Search.
        let id = Id::unique("search");
        let (rect, area) = ui.allocate_exact_size(vec2(230.0, 34.0), Sense::click());
        let line = if ui.memory(|m| m.has_focus(id)) { ACCENT } else { skin.field_line };
        ui.painter().rect(rect, 17, skin.field, Stroke::new(1.0, line), StrokeKind::Inside);
        paint_glyph(ui.painter(), glyph::SEARCH, rect.left_center() + vec2(20.0, 0.0), 14.0, skin.soft, 1.2);
        if area.clicked() {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let inside = Rect::from_min_max(rect.min + vec2(35.0, 0.0), rect.max - vec2(12.0, 0.0));
        let mut inner = ui.new_child(UiBuilder::new().max_rect(inside).layout(Layout::left_to_right(Align::Center)));
        inner.add(
            TextEdit::singleline(&mut self.list.search)
                .id(id)
                .hint_text(RichText::new("Search profiles").color(skin.soft))
                .frame(Frame::NONE)
                .margin(Margin::ZERO)
                .desired_width(inside.width()),
        );
        ui.add_space(8.0);
        if icon_btn("Refresh the list", glyph::REFRESH).height(34.0).width(34.0).show(ui).on_hover_text("Refresh the list").clicked()
        {
            self.run(crate::core::Core::catch_up);
        }
        if !self.list.ticks.is_empty() {
            ui.add_space(10.0);
            self.ticked_tools(ui);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            let more = CornerRadius { ne: 17, se: 17, nw: 0, sw: 0 };
            let menu_btn = icon_btn("More to add", glyph::DOWN).kind(Kind::Main).height(34.0).width(32.0).round(more).show(ui);
            Popup::menu(&menu_btn).align(RectAlign::BOTTOM_END).gap(6.0).width(200.0).frame(menu(ui)).show(|ui| {
                if menu_item(ui, "Add profile", Kind::Bare, true) {
                    self.open_add();
                }
                if menu_item(ui, "New project", Kind::Bare, true) {
                    self.new_project(false);
                }
            });
            let first = CornerRadius { nw: 17, sw: 17, ne: 0, se: 0 };
            if btn("Add profile", Kind::Main).glyph(glyph::PLUS).height(34.0).round(first).show(ui).clicked() {
                self.open_add();
            }
        });
    }

    // What can be done with the ticked profiles.
    fn ticked_tools(&mut self, ui: &mut Ui) {
        let skin = skin(ui);
        let ticks: Vec<String> = self.list.ticks.iter().cloned().collect();
        let mut done = false;
        ui.spacing_mut().item_spacing.x = 4.0;
        text(ui, format!("{} selected", ticks.len()), semi(12.0), skin.accent_ink);
        ui.add_space(4.0);
        if btn("Open", Kind::Quiet).show(ui).on_hover_text("Open the ticked profiles").clicked() {
            let keys = self.in_list_order(&ticks);
            self.run(move |core| core.open_many(&keys));
            done = true;
        }
        let site = btn("Open website", Kind::Quiet).show(ui);
        if site.on_hover_text("Open one website in the ticked profiles").clicked() {
            let keys = self.in_list_order(&ticks);
            self.over.open_site(keys, None, 0);
        }
        let project = btn("Project", Kind::Quiet).after(glyph::DOWN).show(ui);
        let grouped = self.view.profiles.iter().any(|p| p.project.is_some() && self.list.ticks.contains(&p.key));
        Popup::menu(&project).gap(6.0).width(200.0).frame(menu(ui)).show(|ui| {
            if menu_item(ui, "Put in a project", Kind::Bare, true) {
                let keys = self.in_list_order(&ticks);
                self.run(move |core| core.put_in_project(&keys));
                done = true;
            }
            if menu_item(ui, "Take out of project", Kind::Bare, grouped) {
                let keys = self.in_list_order(&ticks);
                self.run(move |core| core.take_out_of_project(&keys));
                done = true;
            }
        });
        if icon_btn("Untick them all", glyph::CLOSE).show(ui).on_hover_text("Untick them all").clicked() || done {
            self.list.ticks.clear();
        }
    }

    fn in_list_order(&self, keys: &[String]) -> Vec<String> {
        self.view.profiles.iter().map(|p| p.key.clone()).filter(|key| keys.contains(key)).collect()
    }

    fn table_head(&mut self, ui: &mut Ui) {
        let skin = skin(ui);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, skin.line));
        let mut all = !self.view.profiles.is_empty() && self.view.profiles.iter().all(|p| self.list.ticks.contains(&p.key));
        let mut inner = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(PAD, 7.0))));
        if check(&mut inner, &mut all, "").on_hover_text("Tick every profile").changed() {
            self.list.ticks =
                if all { self.view.profiles.iter().map(|p| p.key.clone()).collect() } else { HashSet::new() };
        }
        ui.painter().text(pos2(rect.left() + 48.0, rect.center().y), Align2::LEFT_CENTER, "Name", plain(12.0), skin.soft);
        keys(ui, pos2(rect.right() - PAD, rect.center().y));
    }

    // Shown while a project's profile is dragged: drop it here to take it out.
    fn drop_out(&mut self, ui: &mut Ui) {
        let skin = skin(ui);
        let (outer, response) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        let rect = outer.shrink2(vec2(14.0, 7.0));
        let over = response.dnd_hover_payload::<Dragged>().is_some();
        let line = if over { ACCENT } else { skin.soft };
        if over {
            ui.painter().rect_filled(rect, 16, skin.picked);
        }
        let edge = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
        ui.painter().extend(Shape::dashed_line(&edge, Stroke::new(1.5, line), 6.0, 5.0));
        let words = "Drop here to take it out of its project";
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, words, plain(12.0), skin.ink);
        if let Some(what) = response.dnd_release_payload::<Dragged>() {
            self.dropped(&what, None);
        }
    }

    fn dropped(&mut self, what: &Arc<Dragged>, project: Option<String>) {
        let Dragged { key, parked, .. } = (**what).clone();
        self.run(move |core| {
            if parked { core.move_parked(&key, project.as_deref()) } else { core.move_to_project(&key, project.as_deref()) }
        });
    }

    // A project's bar: fold it with a click, open or park it with the buttons
    // that show while it is pointed at, the rest under the dots.
    fn project_bar(&mut self, ui: &mut Ui, at: usize, group: &Group) {
        let skin = skin(ui);
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
        let shut = self.list.shut.contains(&group.id);
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, !shut, &group.name));
        if self.list.find.as_deref() == Some(group.id.as_str()) {
            ui.scroll_to_rect(rect, Some(Align::Min));
            self.list.find = None;
        }
        let over = response.dnd_hover_payload::<Dragged>().is_some();
        if let Some(what) = response.dnd_release_payload::<Dragged>() {
            self.dropped(&what, Some(group.id.clone()));
        }
        if response.clicked() && !self.list.shut.remove(&group.id) {
            self.list.shut.insert(group.id.clone());
        }
        let menu_id = Id::unique(("project menu", &group.id));
        let pointed = ui.rect_contains_pointer(rect) || Popup::is_id_open(ui.ctx(), menu_id);
        if !ui.is_rect_visible(rect) {
            return;
        }
        let painter = ui.painter();
        painter.rect_filled(rect, 0, if over { skin.picked } else if pointed { skin.hover } else { skin.bar });
        painter.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, skin.line));
        if over {
            painter.rect_stroke(rect.shrink(1.0), 6, Stroke::new(2.0, ACCENT), StrokeKind::Inside);
        }
        let y = rect.center().y;
        let icon = if shut { glyph::RIGHT } else { glyph::DOWN };
        paint_glyph(painter, icon, pos2(rect.left() + PAD + 13.0, y), 18.0, skin.soft, 1.3);
        let swatch = Rect::from_center_size(pos2(rect.left() + ELBOW + 2.0, y), Vec2::splat(26.0));
        painter.rect_filled(swatch, 9, project_colour(at));
        painter.text(swatch.center(), Align2::CENTER_CENTER, letter(group), semi(12.0), Color32::WHITE);

        // Buttons from the right, so the name knows how much room it has.
        let mut tools = ui.new_child(
            UiBuilder::new().max_rect(rect.shrink2(vec2(PAD, 0.0))).layout(Layout::right_to_left(Align::Center)),
        );
        tools.spacing_mut().item_spacing.x = 6.0;
        let dots = icon_btn("More for this project", glyph::DOTS).width(34.0).show(&mut tools);
        Popup::menu(&dots).id(menu_id).align(RectAlign::BOTTOM_END).gap(4.0).width(200.0).frame(menu(&tools)).show(|ui| {
            self.project_menu(ui, at, group);
        });
        if pointed {
            if !group.parked.is_empty() && small("Unpark project", Kind::Main).show(&mut tools).clicked() {
                let (id, ids) = (group.id.clone(), group.parked.iter().map(|p| p.id.clone()).collect::<Vec<_>>());
                self.run(move |core| core.reopen_members(&id, &ids));
            }
            if !group.members.is_empty() {
                let id = group.id.clone();
                if small("Park project", Kind::Quiet).dashed().show(&mut tools).clicked() {
                    self.run(move |core| core.park_project(&id));
                }
                self.project_toggle(&mut tools, group, " project", 26.0);
            }
        }
        let room = tools.min_rect().left() - 12.0;
        let x = swatch.right() + 10.0;
        let named = clipped(ui, ui.painter(), pos2(x, y), &group.name, semi(15.0), skin.ink, room - x - 60.0);
        if !group.tag.is_empty() && x + named + 60.0 < room {
            tag(ui, pos2(x + named + 9.0, y), &group.tag);
        }
        if !pointed {
            let line = match (group.members.len(), group.parked.len()) {
                (0, 0) => "Empty".into(),
                (open, 0) => format!("{open} in Chrome"),
                (open, parked) => format!("{open} in Chrome, {parked} parked"),
            };
            ui.painter().text(pos2(room, y), Align2::RIGHT_CENTER, line, plain(12.0), skin.soft);
        }
        response.on_hover_cursor(CursorIcon::PointingHand);
    }

    // Close while even one of its profiles has a window, Open once none has.
    pub(super) fn project_toggle(&mut self, ui: &mut Ui, group: &Group, word: &str, height: f32) {
        let running = group.members.iter().any(|at| self.view.profiles[*at].running);
        let id = group.id.clone();
        let size = if height < 24.0 { 11.0 } else { 11.5 };
        if running {
            let name = format!("Close{word}");
            let shown = btn(&name, Kind::Quiet).height(height).size(size).pad(11.0).show(ui);
            if shown.on_hover_text("Close the windows of its open profiles").clicked() {
                self.run(move |core| core.close_project_windows(&id));
            }
        } else {
            let name = format!("Open{word}");
            let shown = btn(&name, Kind::Main).height(height).size(size).pad(11.0).show(ui);
            if shown.on_hover_text("Open every profile in it").clicked() {
                self.run(move |core| core.open_project_windows(&id));
            }
        }
    }

    fn project_menu(&mut self, ui: &mut Ui, at: usize, group: &Group) {
        let id = group.id.clone();
        if menu_item(ui, "Open website in all", Kind::Bare, true) {
            let keys: Vec<String> = group.members.iter().map(|at| self.view.profiles[*at].key.clone()).collect();
            if !keys.is_empty() {
                self.over.open_site(keys, Some((group.id.clone(), group.name.clone())), group.parked.len());
            } else if group.parked.is_empty() {
                self.say(&format!("\"{}\" has no profiles yet.", group.name));
            } else {
                self.say(&format!("Every profile in \"{}\" is parked. Unpark one first.", group.name));
            }
        }
        if menu_item(ui, "Add desktop shortcut", Kind::Bare, true) {
            let id = id.clone();
            let colour = PROJECT_COLOURS[at % PROJECT_COLOURS.len()];
            self.run(move |core| core.make_project_shortcut(&id, colour));
        }
        if menu_item(ui, "Rename", Kind::Bare, true) {
            let id = id.clone();
            self.run(move |core| core.rename_project(&id));
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
        ui.painter().hline(rect.x_range().shrink(4.0), rect.center().y, Stroke::new(1.0, skin(ui).line));
        if menu_item(ui, "Ungroup", Kind::Bare, true) {
            let id = id.clone();
            self.run(move |core| core.ungroup_project(&id));
        }
        if menu_item(ui, "Delete", Kind::Danger, true) {
            self.run(move |core| core.delete_project(&id));
        }
    }

    // --------------------------------------------------------------- rows --
    fn row(&mut self, ui: &mut Ui, row: &Row, branch: Branch) {
        let skin = skin(ui);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let editing = self.list.editing.as_ref().is_some_and(|(key, _)| *key == row.key);
        let response = ui.interact(rect, Id::unique(("row", &row.key)), if editing { Sense::hover() } else { Sense::drag() });
        let (key, name) = (row.key.clone(), row.name.clone());
        lift(ui, &response, Dragged { key, parked: false, in_project: branch.is_some(), name });
        let picked = self.list.ticks.contains(&row.key);
        let pointed = ui.rect_contains_pointer(rect) && !ui.ctx().any_popup_open();
        self.row_back(ui, rect, branch, if picked { skin.picked } else if pointed { skin.hover } else { skin.card });

        let mut on = picked;
        let mut corner = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(rect.min + vec2(PAD, 16.0), vec2(20.0, 24.0))));
        if check(&mut corner, &mut on, "").changed() && !self.list.ticks.remove(&row.key) {
            self.list.ticks.insert(row.key.clone());
        }

        let mut tools = ui.new_child(
            UiBuilder::new().max_rect(rect.shrink2(vec2(PAD, 0.0))).layout(Layout::right_to_left(Align::Center)),
        );
        tools.spacing_mut().item_spacing.x = 4.0;
        if pointed {
            self.row_tools(&mut tools, row, branch.is_some());
        }
        let room = if pointed { tools.min_rect().left() - 10.0 } else { rect.right() - PAD };
        let x = self.face(ui, rect, &row.thumb, branch, if row.running { OPEN } else { IDLE }, false);
        self.name(ui, row, pos2(x, rect.center().y), room - x);
    }

    fn row_tools(&mut self, ui: &mut Ui, row: &Row, in_project: bool) {
        let key = row.key.clone();
        if in_project {
            let park = small("Park", Kind::Quiet).dashed().show(ui);
            let why = "Take it out of Chrome, keeping its tabs, cookies and logins, until you unpark it";
            if park.on_hover_text(why).clicked() {
                let key = key.clone();
                self.run(move |core| core.park_profile(&key));
            }
        }
        let bin = icon_btn("Delete this profile", glyph::TRASH).kind(Kind::Quiet).show(ui);
        if bin.on_hover_text("Delete this profile").clicked() {
            let key = key.clone();
            self.run(move |core| core.delete_profile(&key));
        }
        // With its own picture a profile offers to put Chrome's back; without
        // one, to choose one.
        if row.picture == Picture::None {
            if icon_btn("Choose a picture", glyph::PICTURE).show(ui).on_hover_text("Choose a picture").clicked() {
                let key = key.clone();
                self.run(move |core| core.change_picture(&key));
            }
        } else if icon_btn("Put the Chrome picture back", glyph::UNDO)
            .show(ui)
            .on_hover_text("Put the Chrome picture back")
            .clicked()
        {
            let key = key.clone();
            self.run(move |core| core.put_picture_back(&key));
        }
        if row.running {
            let shut = small("Close", Kind::Quiet).show(ui);
            if shut.on_hover_text("Close its Chrome windows; its tabs come back when it opens again").clicked() {
                self.run(move |core| core.close_windows(&key));
            }
        } else if small("Open", Kind::Main).show(ui).on_hover_text("Open this profile").clicked() {
            self.run(move |core| core.open_profile(&key));
        }
    }

    // The name is a box to type in once it is clicked.
    fn name(&mut self, ui: &mut Ui, row: &Row, at: Pos2, room: f32) {
        let skin = skin(ui);
        let id = Id::unique(("name", &row.key));
        let font = plain(13.5);
        if let Some((_, typed)) = self.list.editing.as_mut().filter(|(key, _)| *key == row.key) {
            let wide = ui.painter().layout_no_wrap(typed.clone(), font.clone(), skin.ink).size().x + 24.0;
            let rect = Rect::from_min_size(at - vec2(7.0, 14.0), vec2(wide.clamp(80.0, room.max(80.0)), 28.0));
            ui.painter().rect(rect, 8, skin.field, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
            let mut inner = ui.new_child(
                UiBuilder::new().max_rect(rect.shrink2(vec2(7.0, 0.0))).layout(Layout::left_to_right(Align::Center)),
            );
            let edit = TextEdit::singleline(typed).id(id).font(font).frame(Frame::NONE).margin(Margin::ZERO);
            let response = inner.add(edit.desired_width(rect.width() - 14.0));
            if response.lost_focus() {
                let typed = std::mem::take(typed);
                self.list.editing = None;
                let gave_up = ui.input(|i| i.key_pressed(Key::Escape));
                if !gave_up && !typed.trim().is_empty() && typed != row.name {
                    let key = row.key.clone();
                    self.run(move |core| core.rename_profile(&key, &typed));
                }
            }
            return;
        }
        let used = clipped(ui, ui.painter(), at, &row.name, font, skin.ink, room);
        let rect = Rect::from_min_size(at - vec2(7.0, 14.0), vec2(used + 14.0, 28.0));
        let response = ui.interact(rect, id.with("shown"), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Rename {}", row.name)));
        if response.hovered() || response.has_focus() {
            ui.painter().rect_stroke(rect, 8, Stroke::new(1.0, skin.button_line), StrokeKind::Inside);
        }
        let about = match row.picture {
            Picture::Waiting => format!("{}\nIts picture is waiting: no picture slot was free.", row.about),
            _ => row.about.clone(),
        };
        if response.on_hover_text(about).on_hover_cursor(CursorIcon::Text).clicked() {
            self.list.editing = Some((row.key.clone(), row.name.clone()));
            ui.memory_mut(|m| m.request_focus(id));
        }
    }

    // A parked profile: out of Chrome, its data kept, waiting.
    fn parked_row(&mut self, ui: &mut Ui, entry: &Parked, project: Option<&str>, branch: Branch) {
        let skin = skin(ui);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let response = ui.interact(rect, Id::unique(("parked", &entry.id)), Sense::drag());
        let (key, name) = (entry.id.clone(), entry.name.clone());
        lift(ui, &response, Dragged { key, parked: true, in_project: branch.is_some(), name });
        let pointed = ui.rect_contains_pointer(rect) && !ui.ctx().any_popup_open();
        self.row_back(ui, rect, branch, if pointed { skin.hover } else { skin.card });
        let mut tools = ui.new_child(
            UiBuilder::new().max_rect(rect.shrink2(vec2(PAD, 0.0))).layout(Layout::right_to_left(Align::Center)),
        );
        if pointed {
            let back = small("Unpark", Kind::Main).show(&mut tools);
            if back.on_hover_text("Bring it back into Chrome with everything it had").clicked() {
                self.unpark(entry.id.clone(), project.map(String::from));
            }
        }
        let room = if pointed { tools.min_rect().left() - 10.0 } else { rect.right() - PAD };
        let x = self.face(ui, rect, &entry.thumb, branch, PARKED, true);
        let y = rect.center().y;
        let used = clipped(ui, ui.painter(), pos2(x, y), &entry.name, plain(13.5), skin.soft, room - x - 110.0);
        let line = format!("Parked  -  {}", entry.about);
        clipped(ui, ui.painter(), pos2(x + used + 12.0, y), &line, plain(11.0), skin.soft, room - x - used - 12.0);
    }

    pub(super) fn unpark(&mut self, id: String, project: Option<String>) {
        self.run(move |core| match &project {
            Some(project) => core.reopen_members(project, &[id]),
            None => core.unpark_single(&id),
        });
    }

    fn row_back(&self, ui: &Ui, rect: Rect, branch: Branch, fill: Color32) {
        let painter = ui.painter();
        painter.rect_filled(rect, 0, fill);
        painter.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, skin(ui).line));
        // The line comes down from the project's swatch and turns into the row.
        let Some((colour, last)) = branch else { return };
        let (x, y) = (rect.left() + ELBOW + 1.0, rect.center().y);
        let stroke = Stroke::new(2.0, colour);
        let bend = (0..=6).map(|i| pos2(x + 9.0, y - 9.0) + 9.0 * Vec2::angled(std::f32::consts::PI * (1.0 - i as f32 / 12.0)));
        let line = std::iter::once(pos2(x, rect.top())).chain(bend).chain([pos2(x + 15.0, y)]).collect();
        painter.line(line, stroke);
        if !last {
            painter.vline(x, rect.y_range(), stroke);
        }
    }

    // The picture and the dot beside it. Returns where the name begins.
    fn face(&mut self, ui: &Ui, rect: Rect, thumb: &Thumb, branch: Branch, dot: Color32, faint: bool) -> f32 {
        let x = rect.left() + if branch.is_some() { 86.0 } else { 48.0 };
        self.art.paint(ui.painter(), thumb, pos2(x + 15.0, rect.center().y), 30.0, faint);
        ui.painter().circle_filled(pos2(x + 41.0, rect.center().y), 4.0, dot);
        x + 56.0
    }
}

// Only once the mouse has moved: a press on one of the row's buttons is no drag,
// and the drop zone opening above would push the button from under the mouse.
fn lift(ui: &Ui, row: &Response, what: Dragged) {
    let moved = ui.input(|i| i.pointer.press_origin().zip(i.pointer.latest_pos()).is_some_and(|(a, b)| a.distance(b) > 6.0));
    if row.dragged() && moved && !DragAndDrop::has_any_payload(ui.ctx()) {
        DragAndDrop::set_payload(ui.ctx(), what);
    }
}

struct Dragging {
    from_project: bool,
}

fn dragging(ctx: &Context) -> Dragging {
    Dragging { from_project: DragAndDrop::payload::<Dragged>(ctx).is_some_and(|what| what.in_project) }
}

fn small(text: &str, kind: Kind) -> Btn<'_> {
    btn(text, kind).height(26.0).size(11.5).pad(11.0)
}

pub fn letter(group: &Group) -> String {
    let from = if group.tag.is_empty() { &group.name } else { &group.tag };
    from.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or("?".into())
}

fn tag(ui: &Ui, at: Pos2, words: &str) {
    let skin = skin(ui);
    let galley = ui.painter().layout_no_wrap(words.to_string(), semi(11.0), skin.soft);
    let rect = Rect::from_min_size(at - vec2(0.0, 10.0), vec2(galley.size().x + 16.0, 20.0));
    ui.painter().rect_filled(rect, 10, skin.line);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, skin.soft);
}

// What the dots mean, right-aligned at a point.
pub fn keys(ui: &Ui, right: Pos2) {
    let skin = skin(ui);
    let mut x = right.x;
    for (words, colour) in [("Parked", PARKED), ("No window", IDLE), ("Open", OPEN)] {
        let shown = ui.painter().text(pos2(x, right.y), Align2::RIGHT_CENTER, words, plain(11.0), skin.soft);
        ui.painter().circle_filled(pos2(shown.left() - 9.0, right.y), 4.0, colour);
        x = shown.left() - 26.0;
    }
}

pub fn blank(ui: &mut Ui, icon: &str, words: &str) {
    ui.add_space(44.0);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
        paint_glyph(ui.painter(), icon, rect.center(), 24.0, IDLE, 1.6);
        ui.add_space(8.0);
        ui.set_max_width(520.0);
        soft(ui, words, 13.0);
    });
    ui.add_space(44.0);
}
