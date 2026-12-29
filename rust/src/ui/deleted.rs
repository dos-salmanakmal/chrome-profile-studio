// The Deleted page: profiles taken out of Chrome, ready to be put back.
use super::home::blank;
use super::look::*;
use super::Studio;
use crate::view::{Gone, Kept};
use eframe::egui::*;

// How wide the columns after the name are.
const WHEN: f32 = 150.0;
const SIZE: f32 = 90.0;
const KEPT: f32 = 190.0;
const ACTIONS: f32 = 240.0;

impl Studio {
    pub(super) fn deleted_page(&mut self, ui: &mut Ui) {
        let view = self.view.clone();
        ScrollArea::vertical().id_salt("deleted").auto_shrink(false).show(ui, |ui| {
            let width = ui.available_width() - 26.0;
            ui.set_max_width(width);
            card(ui, Margin::ZERO).show(ui, |ui| {
                ui.set_width(width - 2.0);
                let skin = skin(ui);
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, skin.line));
                let columns = columns(rect);
                for (x, words) in columns.into_iter().zip(["Profile", "Deleted", "Size", "What is kept", "Actions"]) {
                    ui.painter().text(pos2(x, rect.center().y), Align2::LEFT_CENTER, words, plain(12.0), skin.soft);
                }
                for gone in &view.deleted {
                    own(ui, &gone.id, |ui| self.gone(ui, gone));
                }
                if view.deleted.is_empty() {
                    let words = "Nothing deleted. Anything you remove lands here with its tabs, cookies and logins - \
                                 including a profile you delete in Chrome itself.";
                    blank(ui, glyph::TRASH, words);
                }
                ui.add_space(10.0);
            });
            ui.add_space(20.0);
        });
    }

    fn gone(&mut self, ui: &mut Ui, gone: &Gone) {
        let skin = skin(ui);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        if ui.rect_contains_pointer(rect) {
            ui.painter().rect_filled(rect, 0, skin.hover);
        }
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, skin.line));
        let y = rect.center().y;
        let [name, when, size, kept, actions] = columns(rect);
        self.art.paint(ui.painter(), &gone.thumb, pos2(name + 15.0, y), 30.0, false);
        clipped(ui, ui.painter(), pos2(name + 42.0, y), &gone.name, plain(13.5), skin.ink, when - name - 54.0);
        ui.painter().text(pos2(when, y), Align2::LEFT_CENTER, &gone.when, plain(12.5), skin.soft);
        ui.painter().text(pos2(size, y), Align2::LEFT_CENTER, &gone.size, plain(12.5), skin.soft);
        kept_mark(ui, pos2(kept, y), gone.kept);

        let area = Rect::from_min_max(pos2(actions, rect.top()), rect.right_bottom());
        let mut tools = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Center)));
        tools.spacing_mut().item_spacing.x = 6.0;
        let again = matches!(gone.kept, Kept::BackInChrome | Kept::NowMissing);
        if btn(if again { "Restore again" } else { "Restore" }, Kind::Main).show(&mut tools).clicked() {
            let id = gone.id.clone();
            self.run(move |core| core.restore_deleted(&id));
        }
        if btn("Delete forever", Kind::Danger).show(&mut tools).clicked() {
            let id = gone.id.clone();
            self.run(move |core| core.forget_deleted(&id));
        }
    }
}

fn columns(rect: Rect) -> [f32; 5] {
    let actions = rect.right() - ACTIONS;
    let kept = actions - KEPT;
    [rect.left() + 18.0, kept - SIZE - WHEN, kept - SIZE, kept, actions]
}

// A copy kept after a restore is not waiting to be restored; it is insurance
// while Chrome proves it is holding on to the profile, and says so plainly.
fn kept_mark(ui: &Ui, at: Pos2, kept: Kept) {
    let skin = skin(ui);
    let (words, colour, why) = match kept {
        Kept::Everything => ("Everything", OPEN, "The whole profile is kept, extensions included."),
        Kept::Essentials => (
            "Tabs and logins",
            skin.soft,
            "Deleted inside Chrome, so only the safety copy exists: tabs, cookies, logins, bookmarks and history.",
        ),
        Kept::BackInChrome => (
            "Copy kept",
            Color32::from_rgb(0x2B, 0xB3, 0xC0),
            "The profile is back in Chrome and this copy is kept until you delete it.",
        ),
        Kept::NowMissing => (
            "Restored, now missing",
            PARKED,
            "This copy was restored, but the profile is not in Chrome now. Restoring again is safe.",
        ),
    };
    let galley = ui.painter().layout_no_wrap(words.into(), semi(11.5), skin.ink);
    let rect = Rect::from_min_size(at - vec2(0.0, 11.0), vec2(galley.size().x + 32.0, 22.0));
    ui.painter().rect(rect, 11, colour.gamma_multiply(0.14), Stroke::new(1.0, colour.gamma_multiply(0.4)), StrokeKind::Inside);
    ui.painter().circle_filled(rect.left_center() + vec2(13.0, 0.0), 3.5, colour);
    ui.painter().galley(rect.left_center() + vec2(22.0, -galley.size().y / 2.0), galley, skin.ink);
    ui.interact(rect, ui.scope_id().with(("kept", at.y as i32)), Sense::hover()).on_hover_text(why);
}
