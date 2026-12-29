// The thread that owns the Core. The window sends it work; it does one thing
// at a time, and looks after Chrome's windows in between.
use crate::core::{Answer, Ask, Buttons, Core, Host, Paths, Tone};
use crate::panel::Said;
use crate::view::View;
use eframe::egui::Context;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_UNAWARE};

type Job = Box<dyn FnOnce(&mut Core) -> Said + Send>;

// What the window reads each time it draws.
#[derive(Default)]
pub struct Shown {
    pub view: Arc<View>,
    pub said: Option<String>,
    pub asks: VecDeque<(Ask, Sender<Answer>)>,
    pub progress: Option<(String, String, u8)>,
}

struct Shared {
    shown: Mutex<Shown>,
    stop: AtomicBool,  // the job on screen was cancelled
    stale: AtomicBool, // the lists changed since they were last read
    waiting: AtomicUsize,
    ctx: Context,
}

impl Shared {
    fn shown(&self) -> MutexGuard<'_, Shown> {
        self.shown.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

struct Out(Arc<Shared>);

impl Host for Out {
    fn ask(&self, ask: Ask) -> Receiver<Answer> {
        let (reply, answer) = channel();
        self.0.shown().asks.push_back((ask, reply));
        self.0.ctx.request_repaint();
        answer
    }

    fn status(&self, line: &str) {
        self.0.shown().said = Some(line.into());
        self.0.ctx.request_repaint();
    }

    fn progress(&self, step: Option<(&str, &str, u8)>) -> bool {
        let mut shown = self.0.shown();
        if step.is_none() {
            self.0.stop.store(false, Relaxed);
        }
        let step = step.map(|(title, line, part)| (title.into(), line.into(), part));
        if shown.progress != step {
            shown.progress = step;
            self.0.ctx.request_repaint();
        }
        !self.0.stop.load(Relaxed)
    }

    fn changed(&self) {
        self.0.stale.store(true, Relaxed);
    }
}

pub struct Worker {
    jobs: Sender<Job>,
    shared: Arc<Shared>,
}

impl Worker {
    pub fn start(paths: Paths, chrome: String, watch: bool, ctx: Context) -> Worker {
        let (jobs, work) = channel();
        let shared = Arc::new(Shared {
            shown: Default::default(),
            stop: AtomicBool::new(false),
            stale: AtomicBool::new(true),
            waiting: AtomicUsize::new(0),
            ctx,
        });
        let own = shared.clone();
        std::thread::spawn(move || run(paths, &chrome, watch, &own, &work));
        Worker { jobs, shared }
    }

    pub fn shown(&self) -> MutexGuard<'_, Shown> {
        self.shared.shown()
    }

    pub fn run(&self, job: impl FnOnce(&mut Core) -> Said + Send + 'static) {
        self.shared.waiting.fetch_add(1, Relaxed);
        if self.jobs.send(Box::new(job)).is_err() {
            self.shared.waiting.fetch_sub(1, Relaxed);
        }
    }

    pub fn busy(&self) -> bool {
        self.shared.waiting.load(Relaxed) > 0
    }

    pub fn stop(&self) {
        self.shared.stop.store(true, Relaxed);
    }

    // Takes the question on screen off the list, from any thread.
    pub fn question_done(&self) -> impl FnOnce() + Send + 'static {
        let shared = self.shared.clone();
        move || drop(shared.shown().asks.pop_front())
    }

    // A question or notice from the window itself, shown like the Core's own.
    pub fn show(&self, title: &str, body: &str, buttons: Buttons, tone: Tone) -> Receiver<Answer> {
        Out(self.shared.clone()).ask(Ask::Message { title: title.into(), body: body.into(), buttons, tone })
    }
}

fn run(paths: Paths, chrome: &str, watch: bool, shared: &Arc<Shared>, work: &Receiver<Job>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        // The taskbar's badges are looked for in a picture of it. Windows hands
        // an unaware thread that picture at 100%, whatever the screen's scale.
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
    }
    let out = || Box::new(Out(shared.clone()));
    // A list held by another program for a moment is tried again.
    let mut tries = 0;
    let mut core = loop {
        match Core::open(paths.clone(), chrome, out()) {
            Ok(core) => break core,
            Err(_) if tries < 20 => tries += 1,
            Err(error) => {
                let body = format!("The app's own lists cannot be read, so nothing was changed.\n\n{error}\n\nIt will keep trying.");
                let answer = out().ask(Ask::Message {
                    title: "Cannot read the lists".into(),
                    body,
                    buttons: Buttons::Ok,
                    tone: Tone::Warning,
                });
                let _ = answer.recv();
                tries = 0;
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    publish(&mut core, shared); // the lists first, then the slower start-up
    if watch {
        core.start_up();
        shared.stale.store(true, Relaxed);
    }
    let mut looked = Instant::now();
    loop {
        match work.recv_timeout(Duration::from_millis(100)) {
            Ok(job) => {
                let said = catch_unwind(AssertUnwindSafe(|| job(&mut core)))
                    .unwrap_or_else(|_| Err("That did not work: something unexpected went wrong.".into()));
                core.host.progress(None);
                // Read before the line is shown, so the two agree.
                publish(&mut core, shared);
                let (Ok(line) | Err(line)) = said;
                if !line.is_empty() {
                    core.host.status(&line);
                }
                shared.waiting.fetch_sub(1, Relaxed);
                shared.ctx.request_repaint();
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if watch {
            core.taskbar_tick();
            if looked.elapsed() > Duration::from_secs(2) {
                core.live_tick();
                looked = Instant::now();
            }
        }
        if shared.stale.load(Relaxed) {
            publish(&mut core, shared);
        }
    }
}

fn publish(core: &mut Core, shared: &Shared) {
    shared.stale.store(false, Relaxed);
    let view = Arc::new(core.view());
    shared.shown().view = view;
    shared.ctx.request_repaint();
}
