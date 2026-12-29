// The Chrome map: Chrome, a branch to every project, and the chosen project
// fanned out to its profiles. A canvas of its own, to zoom and move around in.
use super::home::{keys, letter};
use super::look::*;
use super::Studio;
use crate::view::{Row, Thumb};
use eframe::egui::epaint::CubicBezierShape;
use eframe::egui::*;

pub struct Map {
    chosen: Option<usize>, // 0 is the profiles in no project
    offset: Vec2,
    zoom: f32,
    moved_by_hand: bool,
}

impl Default for Map {
    fn default() -> Self {
        Map { chosen: None, offset: Vec2::ZERO, zoom: 1.0, moved_by_hand: false }
    }
}

const HEIGHT: f32 = 370.0;
const LOGO_X: f32 = 104.0;
const GROUP_X: f32 = 226.0;
const GROUP_W: f32 = 230.0;
const PEOPLE_X: f32 = GROUP_X + GROUP_W + 70.0;
const PEOPLE_W: f32 = 236.0;
const STEP: f32 = 32.0;
const GROUP_STEP: f32 = 50.0;

struct Person {
    name: String,
    thumb: Thumb,
    // The key of a profile in Chrome and whether it has a window, or the id of
    // a parked one.
    here: Result<(String, bool), String>,
}

struct Branch {
    name: String,
    letter: String,
    colour: Color32,
    people: Vec<Person>,
}

impl Studio {
    fn branches(&self) -> Vec<Branch> {
        let view = &self.view;
        let person = |p: &Row| Person { name: p.name.clone(), thumb: p.thumb.clone(), here: Ok((p.key.clone(), p.running)) };
        let parked = |p: &crate::view::Parked| Person { name: p.name.clone(), thumb: p.thumb.clone(), here: Err(p.id.clone()) };
        let single = view.profiles.iter().filter(|p| p.project.is_none()).map(person);
        let mut all = vec![Branch {
            name: "Single profiles".into(),
            letter: "·".into(),
            colour: SINGLE,
            people: single.chain(view.parked.iter().map(parked)).collect(),
        }];
        for (i, group) in view.projects.iter().enumerate() {
            let members = group.members.iter().map(|at| person(&view.profiles[*at]));
            all.push(Branch {
                name: group.name.clone(),
                letter: letter(group),
                colour: project_colour(i),
                people: members.chain(group.parked.iter().map(parked)).collect(),
            });
        }
        all
    }

    pub(super) fn map_card(&mut self, ui: &mut Ui, width: f32) {
        let skin = skin(ui);
        card(ui, Margin { left: 22, right: 22, top: 20, bottom: 14 }).show(ui, |ui| {
            ui.set_width(width - 46.0);
            let top = ui.next_widget_position();
            text(ui, "Chrome map", semi(17.0), skin.ink);
            ui.add_space(2.0);
            soft(ui, "Point at a project to see its profiles; click a profile to open it or bring it to the front.", 12.0);
            keys(ui, pos2(ui.max_rect().right(), top.y + 14.0));
            ui.add_space(12.0);
            let (stage, response) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::click_and_drag());
            if ui.is_rect_visible(stage) {
                self.map(ui, stage, &response);
            }
        });
    }

    fn map(&mut self, ui: &mut Ui, stage: Rect, response: &Response) {
        let skin = skin(ui);
        ui.painter().rect(stage, 16, skin.stage, Stroke::new(1.0, skin.card_line), StrokeKind::Inside);
        let branches = self.branches();
        // Until one is pointed at, the first project with profiles is shown.
        let first = (1..branches.len()).find(|i| !branches[*i].people.is_empty()).unwrap_or(0);
        let chosen = self.map.chosen.filter(|c| *c < branches.len()).unwrap_or(first);

        // Sized for the biggest group, not the one pointed at, so nothing
        // moves or rescales while going from project to project.
        let most = branches.iter().map(|b| b.people.len()).max().unwrap_or(0) as f32;
        let world = vec2(
            PEOPLE_X + PEOPLE_W + 24.0,
            (HEIGHT - 10.0).max(most * STEP + 40.0).max(branches.len() as f32 * GROUP_STEP + 30.0),
        );
        if !self.map.moved_by_hand {
            self.map.fit(world, stage.size());
        }
        let space = response.contains_pointer() && ui.input(|i| i.key_down(Key::Space)) && ui.memory(|m| m.focused().is_none());
        let zoomed = ui.input(|i| i.zoom_delta());
        if let (Some(at), true) = (response.hover_pos(), zoomed != 1.0) {
            self.map.zoom_at(zoomed, at - stage.min);
        }
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(stage).id_salt("map"));
        ui.set_clip_rect(stage.shrink(1.0).intersect(ui.clip_rect()));

        let (zoom, origin) = (self.map.zoom, stage.min + self.map.offset);
        let at = |x: f32, y: f32| origin + vec2(x, y) * zoom;
        let centred = |i: usize, count: usize, step: f32| world.y / 2.0 + (i as f32 - (count as f32 - 1.0) / 2.0) * step;
        let curve = |from: Pos2, to: Pos2, colour: Color32, wide: f32| {
            let middle = (from.x + to.x) / 2.0;
            let points = [from, pos2(middle, from.y), pos2(middle, to.y), to];
            CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, Stroke::new(wide * zoom.max(0.7), colour))
        };
        let still = if skin.dark { Color32::from_gray(80) } else { Color32::from_rgb(0xC9, 0xCD, 0xD6) };
        for (i, branch) in branches.iter().enumerate() {
            let to = at(GROUP_X, centred(i, branches.len(), GROUP_STEP));
            let (colour, wide) = if i == chosen { (branch.colour, 2.0) } else { (still, 1.4) };
            ui.painter().add(curve(at(LOGO_X + 70.0, world.y / 2.0), to, colour, wide));
        }

        let mut clicked_person = None;
        let people = &branches[chosen].people;
        let from = at(GROUP_X + GROUP_W, centred(chosen, branches.len(), GROUP_STEP));
        for (k, person) in people.iter().enumerate() {
            let y = centred(k, people.len(), STEP);
            let faint = if person.here.is_ok() { 0.7 } else { 0.4 };
            ui.painter().add(curve(from, at(PEOPLE_X, y), branches[chosen].colour.gamma_multiply(faint), 1.3));
            let rect = Rect::from_min_size(at(PEOPLE_X, y - 13.0), vec2(PEOPLE_W, 26.0) * zoom);
            if self.person(ui, rect, zoom, person, space) {
                clicked_person = Some(person);
            }
        }
        if people.is_empty() {
            ui.painter().text(from + vec2(70.0 * zoom, 0.0), Align2::LEFT_CENTER, "Nothing here yet.", plain(12.0), skin.soft);
        }

        for (i, branch) in branches.iter().enumerate() {
            let y = centred(i, branches.len(), GROUP_STEP);
            let rect = Rect::from_min_size(at(GROUP_X, y - 20.0), vec2(GROUP_W, 40.0) * zoom);
            let node = ui.interact(rect, Id::unique(("map group", i)), if space { Sense::hover() } else { Sense::click() });
            let name = format!("{}, {} profiles", branch.name, branch.people.len());
            node.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
            let pointed = ui.rect_contains_pointer(rect);
            if pointed && !response.dragged() {
                self.map.chosen = Some(i);
            }
            let line = if i == chosen { Stroke::new(2.0, branch.colour) } else { Stroke::new(1.0, skin.button_line) };
            let painter = ui.painter();
            painter.rect(rect, 12.0 * zoom, skin.button, line, StrokeKind::Inside);
            let middle = rect.center().y;
            let swatch = Rect::from_center_size(pos2(rect.left() + 19.0 * zoom, middle), Vec2::splat(22.0 * zoom));
            painter.rect_filled(swatch, 8.0 * zoom, branch.colour);
            painter.text(swatch.center(), Align2::CENTER_CENTER, &branch.letter, semi(10.0 * zoom), Color32::WHITE);
            let count = painter.text(
                pos2(swatch.right() + 8.0 * zoom, middle),
                Align2::LEFT_CENTER,
                branch.people.len(),
                semi(17.0 * zoom),
                skin.ink,
            );
            let mut right = rect.right() - 8.0 * zoom;
            let group = i.checked_sub(1).and_then(|g| self.view.projects.get(g)).cloned();
            if let Some(group) = group.filter(|g| pointed && !g.members.is_empty()) {
                let mut tools = ui.new_child(
                    UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 0.0))).layout(Layout::right_to_left(Align::Center)),
                );
                self.project_toggle(&mut tools, &group, "", 22.0);
                right = tools.min_rect().left() - 6.0;
            }
            let x = count.right() + 8.0 * zoom;
            clipped(ui, ui.painter(), pos2(x, middle), &branch.name, semi(12.0 * zoom), skin.ink, right - x);
            if node.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                let id = i.checked_sub(1).map(|g| self.view.projects[g].id.clone()).unwrap_or_default();
                self.show_group(&id);
            }
        }

        // Chrome itself.
        let logo = at(LOGO_X, world.y / 2.0);
        ui.painter().circle(logo, 70.0 * zoom, skin.button, Stroke::new(1.0, skin.button_line));
        let rect = Rect::from_center_size(logo, Vec2::splat(104.0 * zoom));
        paint_texture(ui.painter(), &self.art.chrome, rect, Color32::WHITE);
        let total: usize = branches.iter().map(|b| b.people.len()).sum();
        let below = logo + vec2(0.0, 84.0 * zoom);
        ui.painter().text(below, Align2::CENTER_CENTER, format!("{total} profiles"), semi(13.0 * zoom), skin.ink);

        self.map_controls(ui, stage, world);

        // An empty spot moves the map, and so does anywhere while Space is held.
        if response.dragged() || (space && ui.input(|i| i.pointer.primary_down())) {
            self.map.offset += ui.input(|i| i.pointer.delta());
            self.map.moved_by_hand = true;
            ui.set_cursor_icon(CursorIcon::Grabbing);
        } else if space {
            ui.set_cursor_icon(CursorIcon::Grab);
        }
        // A click opens it or brings its windows forward; a parked one is
        // unparked.
        match clicked_person.map(|p| p.here.clone()) {
            Some(Ok((key, _))) => self.run(move |core| core.focus_profile(&key)),
            Some(Err(id)) => {
                let project = chosen.checked_sub(1).map(|g| self.view.projects[g].id.clone());
                self.unpark(id, project);
            }
            None => {}
        }
    }

    // One profile on the map. True when it was clicked.
    fn person(&mut self, ui: &Ui, rect: Rect, zoom: f32, person: &Person, space: bool) -> bool {
        let skin = skin(ui);
        let which = person.here.as_ref().map(|(key, _)| key).unwrap_or_else(|id| id);
        let sense = if space { Sense::hover() } else { Sense::click() };
        let response = ui.interact(rect, Id::unique(("map person", which)), sense);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &person.name));
        let painter = ui.painter();
        let (fill, line) = if response.hovered() { (skin.picked, ACCENT) } else { (skin.button, skin.button_line) };
        painter.rect(rect, 13.0 * zoom, fill, Stroke::new(1.0, line), StrokeKind::Inside);
        let y = rect.center().y;
        self.art.paint(painter, &person.thumb, pos2(rect.left() + 13.0 * zoom, y), 18.0 * zoom, person.here.is_err());
        let (dot, ink, what) = match &person.here {
            Ok((_, true)) => (OPEN, skin.ink, "click to bring its window to the front"),
            Ok((_, false)) => (IDLE, skin.ink, "click to open it"),
            Err(_) => (PARKED, skin.soft, "click to unpark it"),
        };
        let x = rect.left() + 28.0 * zoom;
        clipped(ui, painter, pos2(x, y), &person.name, plain(11.5 * zoom), ink, rect.right() - x - 24.0 * zoom);
        painter.circle_filled(pos2(rect.right() - 12.0 * zoom, y), 4.0 * zoom, dot);
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{} - {what}", person.name))
            .clicked()
    }

    fn map_controls(&mut self, ui: &mut Ui, stage: Rect, world: Vec2) {
        let skin = skin(ui);
        let rect = Rect::from_min_size(stage.right_bottom() - vec2(146.0, 44.0), vec2(136.0, 34.0));
        ui.painter().rect(rect, 12, skin.button, Stroke::new(1.0, skin.button_line), StrokeKind::Inside);
        let hint = "Hold Space and drag to move  -  Ctrl + wheel to zoom";
        let at = stage.left_bottom() + vec2(14.0, -16.0);
        ui.painter().text(at, Align2::LEFT_CENTER, hint, plain(11.0), skin.soft);
        let mut ui =
            ui.new_child(UiBuilder::new().max_rect(rect.shrink(3.0)).layout(Layout::left_to_right(Align::Center)));
        ui.spacing_mut().item_spacing.x = 0.0;
        let tool = |ui: &mut Ui, name: &str, icon: &str| {
            icon_btn(name, icon).kind(Kind::Bare).width(28.0).height(28.0).round(9).show(ui).on_hover_text(name).clicked()
        };
        let middle = stage.size() / 2.0;
        if tool(&mut ui, "Zoom out", glyph::MINUS) {
            self.map.zoom_at(1.0 / 1.25, middle);
        }
        let (part, _) = ui.allocate_exact_size(vec2(44.0, 28.0), Sense::hover());
        let percent = format!("{:.0}%", self.map.zoom * 100.0);
        ui.painter().text(part.center(), Align2::CENTER_CENTER, percent, plain(11.0), skin.soft);
        if tool(&mut ui, "Zoom in", glyph::PLUS) {
            self.map.zoom_at(1.25, middle);
        }
        if tool(&mut ui, "Fit the map in the card", glyph::FIT) {
            self.map.moved_by_hand = false;
            self.map.fit(world, stage.size());
        }
    }
}

impl Map {
    fn fit(&mut self, world: Vec2, stage: Vec2) {
        self.zoom = (stage.y / world.y).min(stage.x / world.x).clamp(0.35, 1.0);
        let left = stage - world * self.zoom;
        self.offset = vec2(left.x.max(0.0), left.y) / 2.0;
    }

    fn zoom_at(&mut self, by: f32, at: Vec2) {
        let zoom = (self.zoom * by).clamp(0.3, 2.5);
        self.offset = at - (at - self.offset) * (zoom / self.zoom);
        self.zoom = zoom;
        self.moved_by_hand = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooming_keeps_the_spot_under_the_mouse() {
        let mut map = Map { offset: vec2(10.0, 20.0), ..Map::default() };
        let at = vec2(110.0, 70.0);
        let before = (at - map.offset) / map.zoom;
        map.zoom_at(1.5, at);
        assert!(((at - map.offset) / map.zoom - before).length() < 0.01);
        map.fit(vec2(800.0, 740.0), vec2(1000.0, 370.0));
        assert_eq!((map.zoom, map.offset), (0.5, vec2(300.0, 0.0)));
    }
}
