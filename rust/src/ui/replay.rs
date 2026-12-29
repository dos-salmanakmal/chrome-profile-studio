// Debug builds only: clicks through a trial run from a list of steps, one a
// line, and saves pictures of the window. See STUDIO_STEPS in main.rs.
use eframe::egui::*;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Replay {
    steps: VecDeque<String>,
    folder: PathBuf,
    until: Instant,
    at: Pos2,
    shot: Arc<AtomicBool>,
}

impl Replay {
    pub fn from_env() -> Option<Replay> {
        let file = PathBuf::from(std::env::var_os("STUDIO_STEPS")?);
        let steps = std::fs::read_to_string(&file).ok()?.lines().map(String::from).collect();
        let until = Instant::now() + Duration::from_secs(1);
        Some(Replay { steps, folder: file.parent()?.into(), until, at: Pos2::ZERO, shot: Default::default() })
    }

    pub fn step(&mut self, ctx: &Context, input: &mut RawInput, busy: bool) {
        if self.shot.load(Relaxed) {
            return; // a picture is on its way
        }
        // The real mouse stays out of it.
        input.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerGone | Event::PointerButton { .. }));
        input.focused = true;
        if Instant::now() < self.until {
            return;
        }
        self.until = Instant::now() + Duration::from_millis(60);
        let Some(step) = self.steps.pop_front() else { return };
        let (what, rest) = step.split_once(' ').unwrap_or((&step, ""));
        let numbers: Vec<f32> = rest.split(' ').filter_map(|n| n.parse().ok()).collect();
        if let [x, y] = numbers[..] {
            self.at = pos2(x, y);
        }
        let button = |pressed| Event::PointerButton {
            pos: self.at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        match what {
            "move" => input.events.push(Event::PointerMoved(self.at)),
            "click" => {
                input.events.push(Event::PointerMoved(self.at));
                self.steps.push_front("up".into());
                self.steps.push_front("down".into());
            }
            "down" => input.events.push(button(true)),
            "up" => input.events.push(button(false)),
            "type" => input.events.push(Event::Text(rest.into())),
            "key" => {
                if let Some(key) = Key::from_name(rest) {
                    for pressed in [true, false] {
                        let modifiers = Modifiers::NONE;
                        input.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
                    }
                }
            }
            "scroll" => input.events.push(Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                source: MouseWheelSource::Wheel,
                delta: vec2(0.0, numbers.first().copied().unwrap_or(0.0)),
                phase: TouchPhase::Move,
                modifiers: Modifiers::NONE,
            }),
            "wait" => self.until += Duration::from_millis(numbers.first().copied().unwrap_or(0.0) as u64),
            "idle" if busy => self.steps.push_front(step),
            "shot" => {
                let (file, waiting) = (self.folder.join(format!("{rest}.png")), self.shot.clone());
                waiting.store(true, Relaxed);
                let save = move |shot: Arc<ColorImage>| {
                    let [w, h] = shot.resolution().map(|n| n as u32);
                    let bytes = shot.pixels().iter().flat_map(|p| p.to_array()).collect();
                    if let Some(art) = image::RgbaImage::from_raw(w, h, bytes) {
                        let _ = art.save(file);
                    }
                    waiting.store(false, Relaxed);
                };
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(save)));
            }
            "quit" => ctx.send_viewport_cmd(ViewportCommand::Close),
            _ => {}
        }
    }
}
