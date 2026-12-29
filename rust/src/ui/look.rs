// How everything looks: colours for light and dark, fonts, line icons, and the
// few controls the screens are made of.
use crate::view::Thumb;
use eframe::egui::*;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::Arc;

pub const PROJECT_COLOURS: [&str; 6] = ["#7C8CF8", "#F08A24", "#2FAE84", "#E5537A", "#33A9C4", "#A56EE0"];
pub const SINGLE: Color32 = Color32::from_rgb(0xA3, 0xAB, 0xBD);
pub const OPEN: Color32 = Color32::from_rgb(0x2F, 0xAE, 0x84);
pub const PARKED: Color32 = Color32::from_rgb(0xF0, 0x8A, 0x24);
pub const IDLE: Color32 = Color32::from_rgb(0xC3, 0xC8, 0xD2);
pub const ACCENT: Color32 = Color32::from_rgb(0x7C, 0x8C, 0xF8);
pub const DANGER: Color32 = Color32::from_rgb(0xD9, 0x2D, 0x4B);

pub fn project_colour(at: usize) -> Color32 {
    hex(PROJECT_COLOURS[at % PROJECT_COLOURS.len()])
}

fn hex(text: &str) -> Color32 {
    let [r, g, b] = crate::icons::colour(text).unwrap_or([128; 3]);
    Color32::from_rgb(r, g, b)
}

const fn grey(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

#[derive(Clone, Copy)]
pub struct Skin {
    pub dark: bool,
    pub backdrop: Color32,
    pub page: Color32,
    pub card: Color32,
    pub card_line: Color32,
    pub bar: Color32, // a project's bar
    pub hover: Color32,
    pub picked: Color32,
    pub ink: Color32,
    pub soft: Color32,
    pub line: Color32,
    pub button: Color32,
    pub button_line: Color32,
    pub button_hover: Color32,
    pub main: Color32, // the dark button that does the thing
    pub main_ink: Color32,
    pub main_hover: Color32,
    pub field: Color32,
    pub field_line: Color32,
    pub accent_ink: Color32,
    pub stage: Color32, // behind the map
    pub menu: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
}

pub const LIGHT: Skin = Skin {
    dark: false,
    backdrop: grey(0xDFE2E7),
    page: grey(0xF1F2F5),
    card: grey(0xFAFBFC),
    card_line: grey(0xE9EBEF),
    bar: grey(0xF4F5F8),
    hover: grey(0xFFFFFF),
    picked: grey(0xEEF0FE),
    ink: grey(0x1D1F25),
    soft: grey(0x6D717C),
    line: grey(0xE9EBEF),
    button: grey(0xFFFFFF),
    button_line: grey(0xE1E4EA),
    button_hover: grey(0xF1F2F5),
    main: grey(0x1F2128),
    main_ink: grey(0xFFFFFF),
    main_hover: grey(0x30333C),
    field: grey(0xFFFFFF),
    field_line: grey(0xDDE0E6),
    accent_ink: grey(0x4B57B8),
    stage: grey(0xF6F7FA),
    menu: grey(0xFFFFFF),
    danger: DANGER,
    danger_soft: grey(0xFDEBEF),
};

pub const DARK: Skin = Skin {
    dark: true,
    backdrop: grey(0x121317),
    page: grey(0x1A1C21),
    card: grey(0x22252B),
    card_line: grey(0x2C2F36),
    bar: grey(0x25282F),
    hover: grey(0x2A2D34),
    picked: grey(0x2A2D45),
    ink: grey(0xF2F3F7),
    soft: grey(0x9A9EAA),
    line: grey(0x2C2F36),
    button: grey(0x2A2D34),
    button_line: grey(0x3A3E47),
    button_hover: grey(0x363A43),
    main: grey(0xECEDF1),
    main_ink: grey(0x16181D),
    main_hover: grey(0xFFFFFF),
    field: grey(0x1E2025),
    field_line: grey(0x3A3E47),
    accent_ink: grey(0xB9C2FF),
    stage: grey(0x1E2025),
    menu: grey(0x20222A),
    danger: grey(0xFF8A9C),
    danger_soft: grey(0x452430),
};

pub fn skin(ui: &Ui) -> &'static Skin {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}

pub fn plain(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let folder = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or("C:\\Windows".into()).join("Fonts");
    let mut semi = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, file) in [("segoe", "segoeui.ttf"), ("segoe-semi", "seguisb.ttf")] {
        let Ok(bytes) = std::fs::read(folder.join(file)) else { continue };
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
        let list = if name == "segoe" { fonts.families.entry(FontFamily::Proportional).or_default() } else { &mut semi };
        list.insert(0, name.into());
    }
    fonts.families.insert(FontFamily::Name("semi".into()), semi);
    ctx.set_fonts(fonts);
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    for (theme, skin) in [(Theme::Light, &LIGHT), (Theme::Dark, &DARK)] {
        ctx.style_mut_of(theme, |style| {
            style.text_styles.insert(TextStyle::Body, plain(13.0));
            style.text_styles.insert(TextStyle::Button, plain(13.0));
            style.spacing.item_spacing = vec2(8.0, 6.0);
            style.interaction.selectable_labels = false;
            style.interaction.tooltip_delay = 0.6;
            let look = &mut style.visuals;
            look.panel_fill = skin.page;
            look.window_fill = skin.card;
            look.window_stroke = Stroke::new(1.0, skin.card_line);
            look.window_corner_radius = CornerRadius::same(20);
            look.menu_corner_radius = CornerRadius::same(12);
            look.extreme_bg_color = skin.field;
            look.selection.bg_fill = ACCENT.gamma_multiply(0.35);
            look.selection.stroke = Stroke::new(1.0, skin.ink);
            for part in [
                &mut look.widgets.noninteractive,
                &mut look.widgets.inactive,
                &mut look.widgets.hovered,
                &mut look.widgets.active,
                &mut look.widgets.open,
            ] {
                part.fg_stroke = Stroke::new(1.0, skin.ink);
            }
            look.widgets.noninteractive.bg_stroke = Stroke::new(1.0, skin.line);
        });
    }
}

// --------------------------------------------------------------- line icons --
// Paths on a 24 by 24 field, as SVG writes them; "o x y r" adds a circle.
pub mod glyph {
    pub const HOME: &str = "M3 10.5 12 3l9 7.5V21h-6v-6H9v6H3z";
    pub const ADD_PEOPLE: &str = "o9 8 3.4M2.6 20c0-3.6 2.8-5.4 6.4-5.4s6.4 1.8 6.4 5.4M19 8v6M16 11h6";
    pub const PERSON: &str = "o9 8 3.4M2.6 20c0-3.6 2.8-5.4 6.4-5.4s6.4 1.8 6.4 5.4";
    pub const TRASH: &str = "M4 7h16M10 11v6M14 11v6M9 7V4h6v3M6 7l1 13h10l1-13";
    pub const SLIDERS: &str = "M4 7h9M17 7h3M4 17h3M11 17h9o15 7 2o9 17 2";
    pub const ABOUT: &str = "o12 12 9M9.5 9.5A2.5 2.5 0 1 1 12 12v2M12 17.4v.2";
    pub const CHECK: &str = "M20 6 9 17l-5-5";
    pub const MOON: &str = "M20 14.5A8.5 8.5 0 0 1 9.5 4 8.5 8.5 0 1 0 20 14.5z";
    pub const SEARCH: &str = "o11 11 6.5M20 20l-4.2-4.2";
    pub const REFRESH: &str = "M20 11a8 8 0 1 0-2.3 6.3M20 5v6h-6";
    pub const DOWN: &str = "m6 9 6 6 6-6";
    pub const RIGHT: &str = "m9 6 6 6-6 6";
    pub const CLOSE: &str = "M6 6l12 12M18 6 6 18";
    pub const PICTURE: &str = "M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zo9 10 2M4 18l5-5 4 4 3-3 4 4";
    pub const UNDO: &str = "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5";
    pub const PLUS: &str = "M12 5v14M5 12h14";
    pub const MINUS: &str = "M5 12h14";
    pub const FIT: &str = "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5";
    pub const CORNERS: &str = "M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7";
    pub const NUMBERS: &str = "M5 7h2v10M11 7h8M11 12h8M11 17h8";
    pub const FOLDER: &str = "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z";
    pub const DOTS: &str = "o5 12 .6o12 12 .6o19 12 .6";
}

// The lines a path is made of, still on its 24 by 24 field.
fn trace(path: &str) -> Vec<Vec<Pos2>> {
    let mut steps: Vec<(char, Vec<f32>)> = Vec::new();
    let mut chars = path.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_alphabetic() {
            chars.next();
            steps.push((c, Vec::new()));
            continue;
        }
        if c == '-' || c == '.' || c.is_ascii_digit() {
            let mut word = String::new();
            while let Some(&d) = chars.peek() {
                let ends = (d == '-' && !word.is_empty()) || (d == '.' && word.contains('.'));
                if ends || !(d == '-' || d == '.' || d.is_ascii_digit()) {
                    break;
                }
                word.push(d);
                chars.next();
            }
            if let (Some((_, list)), Ok(value)) = (steps.last_mut(), word.parse()) {
                list.push(value);
            }
            continue;
        }
        chars.next();
    }
    let mut lines: Vec<Vec<Pos2>> = Vec::new();
    let (mut at, mut start, mut bend) = (Pos2::ZERO, Pos2::ZERO, Pos2::ZERO);
    for (step, list) in steps {
        let relative = step.is_ascii_lowercase();
        let kind = step.to_ascii_uppercase();
        if kind == 'O' {
            let round = (0..=32).map(|i| pos2(list[0], list[1]) + list[2] * Vec2::angled(i as f32 * PI / 16.0));
            lines.push(round.collect());
            continue;
        }
        if kind == 'Z' {
            at = start;
            if let Some(line) = lines.last_mut() {
                line.push(start);
            }
            continue;
        }
        let size = match kind {
            'H' | 'V' => 1,
            'C' => 6,
            'S' => 4,
            'A' => 7,
            _ => 2,
        };
        for (turn, given) in list.chunks_exact(size).enumerate() {
            let from = if relative { at.to_vec2() } else { Vec2::ZERO };
            let point = |i: usize| pos2(given[i], given[i + 1]) + from;
            let to = match kind {
                'H' => pos2(given[0] + from.x, at.y),
                'V' => pos2(at.x, given[0] + from.y),
                _ => point(size - 2),
            };
            if kind == 'M' && turn == 0 {
                lines.push(vec![to]);
                start = to;
            } else if let Some(line) = lines.last_mut() {
                match kind {
                    'C' | 'S' => {
                        let first = if kind == 'C' { point(0) } else { at + (at - bend) };
                        bend = point(size - 4);
                        for i in 1..=12 {
                            let (t, u) = (i as f32 / 12.0, 1.0 - i as f32 / 12.0);
                            let sum = u * u * u * at.to_vec2()
                                + 3.0 * u * u * t * first.to_vec2()
                                + 3.0 * u * t * t * bend.to_vec2()
                                + t * t * t * to.to_vec2();
                            line.push(sum.to_pos2());
                        }
                    }
                    'A' => arc(at, to, given[0], given[3] != 0.0, given[4] != 0.0, line),
                    _ => line.push(to),
                }
            }
            at = to;
        }
    }
    lines
}

fn arc(from: Pos2, to: Pos2, radius: f32, large: bool, sweep: bool, line: &mut Vec<Pos2>) {
    let half = (to - from) / 2.0;
    let radius = radius.max(half.length());
    let rise = (radius * radius - half.length_sq()).max(0.0).sqrt();
    let side = if large == sweep { -1.0 } else { 1.0 };
    let middle = from + half + half.normalized().rot90() * -1.0 * rise * side;
    let (a, b) = ((from - middle).angle(), (to - middle).angle());
    let mut turn = b - a;
    if sweep && turn < 0.0 {
        turn += 2.0 * PI;
    } else if !sweep && turn > 0.0 {
        turn -= 2.0 * PI;
    }
    line.extend((1..=16).map(|i| middle + radius * Vec2::angled(a + turn * i as f32 / 16.0)));
}

pub fn paint_glyph(painter: &Painter, path: &str, middle: Pos2, size: f32, colour: Color32, width: f32) {
    let scale = size / 24.0;
    for line in trace(path) {
        let line: Vec<Pos2> = line.into_iter().map(|p| middle + (p - pos2(12.0, 12.0)) * scale).collect();
        painter.line(line, Stroke::new(width, colour));
    }
}

// ----------------------------------------------------------------- pictures --
pub struct Art {
    seen: HashMap<usize, (Arc<image::RgbaImage>, TextureHandle)>,
    pub logo: TextureHandle,
    pub chrome: TextureHandle,
}

const SMOOTH: TextureOptions = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR };

fn texture(ctx: &Context, name: &str, art: &image::RgbaImage) -> TextureHandle {
    let size = [art.width() as usize, art.height() as usize];
    ctx.load_texture(name, ColorImage::from_rgba_unmultiplied(size, art.as_raw()), SMOOTH)
}

pub fn app_icon() -> image::RgbaImage {
    // INFALLIBLE: packed into the exe, and read by a test.
    image::load_from_memory(include_bytes!("../../../assets/app.ico")).expect("the app's own icon").into_rgba8()
}

// The Chrome logo: three bands whose edges run along the tangents of the white
// ring, and the blue centre.
fn chrome_logo(side: u32) -> image::RgbaImage {
    const BANDS: [[f32; 3]; 3] = [[251., 188., 4.], [52., 168., 83.], [234., 67., 53.]];
    let radius = side as f32 / 2.0;
    let ring = 0.43 * radius;
    image::RgbaImage::from_fn(side, side, |x, y| {
        let mut sum = [0.0f32; 4];
        for i in 0..16 {
            let at = vec2(x as f32 + (i % 4) as f32 / 4.0 + 0.125, y as f32 + (i / 4) as f32 / 4.0 + 0.125);
            let at = at - vec2(radius, radius);
            let far = at.length();
            let colour = if far > radius {
                continue;
            } else if far < 0.345 * radius {
                [66., 133., 244.]
            } else if far < ring {
                [255.; 3]
            } else {
                // How far round this point's tangent touches the ring.
                let turn = at.angle() - (ring / far).acos() + PI / 2.0;
                BANDS[((turn / (2.0 * PI / 3.0)).rem_euclid(3.0) as usize).min(2)]
            };
            (0..3).for_each(|c| sum[c] += colour[c]);
            sum[3] += 1.0;
        }
        let shown = sum[3].max(1.0);
        image::Rgba([sum[0] / shown, sum[1] / shown, sum[2] / shown, sum[3] / 16.0 * 255.0].map(|v| v.round() as u8))
    })
}

impl Art {
    pub fn new(ctx: &Context) -> Art {
        Art {
            seen: HashMap::new(),
            logo: texture(ctx, "logo", &app_icon()),
            chrome: texture(ctx, "chrome", &chrome_logo(256)),
        }
    }

    // Lets go of pictures no longer shown anywhere but here.
    pub fn tidy(&mut self) {
        self.seen.retain(|_, (art, _)| Arc::strong_count(art) > 1);
    }

    pub fn paint(&mut self, painter: &Painter, thumb: &Thumb, middle: Pos2, side: f32, faint: bool) {
        let strength = if faint { 0.6 } else { 1.0 };
        let rect = Rect::from_center_size(middle, Vec2::splat(side));
        match thumb {
            Thumb::Art(art) => {
                let (_, handle) = self.seen.entry(Arc::as_ptr(art) as usize).or_insert_with(|| {
                    (art.clone(), texture(painter.ctx(), "picture", art))
                });
                paint_texture(painter, handle, rect, Color32::WHITE.gamma_multiply(strength));
            }
            Thumb::Letter(letter) => {
                painter.circle_filled(middle, side / 2.0, grey(0xEDEBFE).gamma_multiply(strength));
                let ink = grey(0x5B47D6).gamma_multiply(strength);
                painter.text(middle, Align2::CENTER_CENTER, letter, semi(side * 0.44), ink);
            }
        }
    }
}

pub fn paint_texture(painter: &Painter, handle: &TextureHandle, rect: Rect, tint: Color32) {
    painter.image(handle.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
}

// ----------------------------------------------------------------- controls --
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Quiet,
    Main,
    Danger,
    // No edge until it is pointed at.
    Bare,
}

pub struct Btn<'a> {
    text: &'a str,
    kind: Kind,
    glyph: Option<&'a str>,
    after: Option<&'a str>,
    height: f32,
    size: f32,
    pad: f32,
    round: Option<CornerRadius>,
    width: f32,
    left: bool,
    dashed: bool,
    on: bool,
}

pub fn btn<'a>(text: &'a str, kind: Kind) -> Btn<'a> {
    let (glyph, after, round) = (None, None, None);
    Btn { text, kind, glyph, after, height: 30.0, size: 12.0, pad: 13.0, round, width: 0.0, left: false, dashed: false, on: true }
}

// A round button holding only an icon; its text is what it is called.
pub fn icon_btn<'a>(name: &'a str, glyph: &'a str) -> Btn<'a> {
    Btn { width: 30.0, pad: 0.0, glyph: Some(glyph), ..btn(name, Kind::Quiet) }
}

impl<'a> Btn<'a> {
    pub fn glyph(self, glyph: &'a str) -> Self {
        Btn { glyph: Some(glyph), ..self }
    }
    pub fn after(self, glyph: &'a str) -> Self {
        Btn { after: Some(glyph), ..self }
    }
    pub fn kind(self, kind: Kind) -> Self {
        Btn { kind, ..self }
    }
    pub fn height(self, height: f32) -> Self {
        Btn { height, ..self }
    }
    pub fn size(self, size: f32) -> Self {
        Btn { size, ..self }
    }
    pub fn pad(self, pad: f32) -> Self {
        Btn { pad, ..self }
    }
    pub fn round(self, round: impl Into<CornerRadius>) -> Self {
        Btn { round: Some(round.into()), ..self }
    }
    pub fn width(self, width: f32) -> Self {
        Btn { width, ..self }
    }
    pub fn left(self) -> Self {
        Btn { left: true, ..self }
    }
    pub fn dashed(self) -> Self {
        Btn { dashed: true, ..self }
    }
    pub fn on(self, on: bool) -> Self {
        Btn { on, ..self }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let skin = skin(ui);
        let only_icon = self.pad == 0.0;
        let ink = match self.kind {
            Kind::Main => skin.main_ink,
            Kind::Danger => skin.danger,
            _ => skin.ink,
        };
        let ink = if self.on { ink } else { ink.gamma_multiply(0.4) };
        let galley = ui.painter().layout_no_wrap(self.text.to_string(), semi(self.size), ink);
        let mark = self.size + 3.0;
        let words = if only_icon { 0.0 } else { galley.size().x };
        let marks = [self.glyph, self.after].iter().flatten().count() as f32 * (mark + if only_icon { 0.0 } else { 6.0 });
        let width = (words + marks + 2.0 * self.pad).max(self.width);
        let sense = if self.on { Sense::click() } else { Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(vec2(width, self.height), sense);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, self.on, self.text));
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let pointed = self.on && (response.hovered() || response.has_focus());
        let (fill, line) = match (self.kind, pointed) {
            (Kind::Main, false) => (skin.main, Color32::TRANSPARENT),
            (Kind::Main, true) => (skin.main_hover, Color32::TRANSPARENT),
            (Kind::Bare, false) => (Color32::TRANSPARENT, Color32::TRANSPARENT),
            (Kind::Bare, true) => (skin.button_hover, Color32::TRANSPARENT),
            (Kind::Danger, true) => (skin.danger_soft, skin.danger_soft),
            (_, false) => (skin.button, skin.button_line),
            (_, true) => (skin.button_hover, skin.button_line),
        };
        let fill = if self.on { fill } else { fill.gamma_multiply(0.5) };
        let round = self.round.unwrap_or(CornerRadius::same((self.height / 2.0) as u8));
        let painter = ui.painter();
        painter.rect_filled(rect, round, fill);
        if response.has_focus() && ui.input(|i| i.pointer.time_since_last_movement() > 1.0) {
            painter.rect_stroke(rect.expand(1.0), round, Stroke::new(1.5, ACCENT), StrokeKind::Outside);
        }
        if self.dashed && self.kind == Kind::Quiet {
            painter.extend(Shape::dashed_line(&outline(rect.shrink(0.5)), Stroke::new(1.0, skin.soft), 3.0, 3.0));
        } else {
            painter.rect_stroke(rect, round, Stroke::new(1.0, line), StrokeKind::Inside);
        }
        let mut x = if self.left { rect.left() + self.pad } else { rect.center().x - (words + marks) / 2.0 };
        if only_icon {
            x = rect.center().x - mark / 2.0;
        }
        let middle = rect.center().y;
        let draw = |glyph: &str, x: f32| {
            paint_glyph(painter, glyph, pos2(x + mark / 2.0, middle), mark, ink, 1.4 * mark / 15.0);
        };
        if let Some(glyph) = self.glyph {
            draw(glyph, x);
            x += mark + 6.0;
        }
        if !only_icon {
            painter.galley(pos2(x, middle - galley.size().y / 2.0), galley, ink);
        }
        if let Some(glyph) = self.after {
            draw(glyph, x + words + 6.0);
        }
        response.on_hover_cursor(if self.on { CursorIcon::PointingHand } else { CursorIcon::Default })
    }
}

// A pill's edge, as one closed line, for the dashed buttons.
fn outline(rect: Rect) -> Vec<Pos2> {
    let radius = rect.height() / 2.0;
    let end = |x: f32, from: f32| {
        (0..=12).map(move |i| pos2(x, rect.center().y) + radius * Vec2::angled(from + PI * i as f32 / 12.0))
    };
    let mut line: Vec<Pos2> = end(rect.right() - radius, -PI / 2.0).chain(end(rect.left() + radius, PI / 2.0)).collect();
    line.push(line[0]);
    line
}

pub fn field(ui: &mut Ui, id: Id, text: &mut String, hint: &str, width: f32) -> Response {
    boxed(ui, id, width, 40.0, |ui, inner| {
        TextEdit::singleline(text)
            .id(id)
            .hint_text(RichText::new(hint).color(skin(ui).soft.gamma_multiply(0.7)))
            .frame(Frame::NONE)
            .margin(Margin::ZERO)
            .desired_width(inner)
            .align(Align2::LEFT_CENTER)
            .show(ui)
            .response
            .response
    })
}

// The rounded box a field sits in; it lights up while it is being typed in.
pub fn boxed(ui: &mut Ui, id: Id, width: f32, height: f32, add: impl FnOnce(&mut Ui, f32) -> Response) -> Response {
    let skin = skin(ui);
    let line = if ui.memory(|m| m.has_focus(id)) { ACCENT } else { skin.field_line };
    let (rect, area) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    ui.painter().rect(rect, 13, skin.field, Stroke::new(1.0, line), StrokeKind::Inside);
    if area.clicked() {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let layout = Layout::left_to_right(if height > 60.0 { Align::Min } else { Align::Center });
    let inside = rect.shrink2(vec2(14.0, if height > 60.0 { 9.0 } else { 0.0 }));
    let mut child = ui.new_child(UiBuilder::new().max_rect(inside).layout(layout));
    add(&mut child, inside.width())
}

pub fn check(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    let skin = skin(ui);
    let galley = ui.painter().layout(text.to_string(), plain(12.5), skin.ink, (ui.available_width() - 26.0).max(60.0));
    let gap = if text.is_empty() { 0.0 } else { 9.0 };
    let size = vec2(17.0 + gap + galley.size().x, galley.size().y.max(24.0));
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, text));
    let square = Rect::from_center_size(pos2(rect.left() + 8.5, rect.center().y), Vec2::splat(16.0));
    let line = if response.hovered() || response.has_focus() { ACCENT } else { IDLE };
    let painter = ui.painter();
    if *on {
        painter.rect_filled(square, 5, skin.main);
        paint_glyph(painter, glyph::CHECK, square.center(), 12.0, skin.main_ink, 1.8);
    } else {
        painter.rect(square, 5, skin.field, Stroke::new(1.5, line), StrokeKind::Inside);
    }
    painter.galley(pos2(rect.left() + 17.0 + gap, rect.center().y - galley.size().y / 2.0), galley, skin.ink);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

// Draws a row whose buttons keep their identity wherever the row stands. Left to
// themselves they are numbered in drawing order, and a row scrolling out of
// sight mid-click would hand that click to another button.
pub fn own(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().scope_id(Id::unique(("row of", id))), add);
}

pub fn text(ui: &mut Ui, words: impl Into<String>, font: FontId, colour: Color32) -> Response {
    ui.label(RichText::new(words).font(font).color(colour))
}

pub fn soft(ui: &mut Ui, words: impl Into<String>, size: f32) -> Response {
    let colour = skin(ui).soft;
    text(ui, words, plain(size), colour)
}

pub fn card(ui: &Ui, padding: Margin) -> Frame {
    let skin = skin(ui);
    Frame::new().fill(skin.card).stroke(Stroke::new(1.0, skin.card_line)).corner_radius(22).inner_margin(padding)
}

pub fn menu(ui: &Ui) -> Frame {
    let skin = skin(ui);
    let shadow = Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(if skin.dark { 90 } else { 35 }) };
    Frame::new()
        .fill(skin.menu)
        .stroke(Stroke::new(1.0, skin.button_line))
        .corner_radius(16)
        .inner_margin(5)
        .shadow(shadow)
}

pub fn menu_item(ui: &mut Ui, text: &str, kind: Kind, on: bool) -> bool {
    let kind = if kind == Kind::Danger { Kind::Danger } else { Kind::Bare };
    let width = ui.available_width().max(190.0);
    let item = btn(text, kind).left().size(13.0).pad(11.0).height(32.0).round(10).width(width).on(on);
    let clicked = if kind == Kind::Danger { item.show_bare(ui) } else { item.show(ui) }.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

impl Btn<'_> {
    // A red menu line has no edge of its own.
    fn show_bare(self, ui: &mut Ui) -> Response {
        ui.scope(|ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(self.width, self.height), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, self.text));
            let skin = skin(ui);
            if response.hovered() || response.has_focus() {
                ui.painter().rect_filled(rect, 10, skin.danger_soft);
            }
            let at = rect.left_center() + vec2(self.pad, 0.0);
            ui.painter().text(at, Align2::LEFT_CENTER, self.text, semi(self.size), skin.danger);
            response.on_hover_cursor(CursorIcon::PointingHand)
        })
        .inner
    }
}

// Text cut short with "…" to fit, painted at the middle of a line.
pub fn clipped(ui: &Ui, painter: &Painter, at: Pos2, words: &str, font: FontId, colour: Color32, width: f32) -> f32 {
    let mut job = text::LayoutJob::simple_singleline(words.to_string(), font, colour);
    job.wrap = text::TextWrapping::truncate_at_width(width.max(10.0));
    let galley = ui.painter().layout_job(job);
    let size = galley.size();
    painter.galley(at - vec2(0.0, size.y / 2.0), galley, colour);
    size.x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_and_logo_can_be_drawn() {
        assert!(app_icon().width() >= 64);
        let logo = chrome_logo(64);
        assert_eq!(logo.get_pixel(32, 32).0[..3], [66, 133, 244]);
        // Red on top, yellow on the right, green on the left, as Chrome has it.
        assert_eq!(logo.get_pixel(30, 4).0[..3], [234, 67, 53]);
        assert_eq!(logo.get_pixel(54, 46).0[..3], [251, 188, 4]);
        assert_eq!(logo.get_pixel(8, 44).0[..3], [52, 168, 83]);
        for path in [glyph::HOME, glyph::MOON, glyph::ABOUT, glyph::PICTURE, glyph::FOLDER, glyph::REFRESH, glyph::UNDO] {
            let points: Vec<Pos2> = trace(path).concat();
            assert!(points.len() > 4 && points.iter().all(|p| (0.0..=24.0).contains(&p.x) && (0.0..=24.0).contains(&p.y)), "{path}");
        }
    }
}
