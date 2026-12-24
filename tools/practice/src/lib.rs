//! The practice programs for the self-test on Windows and Linux. On the Mac the same ones are written in
//! Objective-C, in `scripts/`. They draw everything themselves, write down everything that reaches them, and
//! so are the ones that judge.

use softbuffer::{Context, Surface};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{Window, WindowId};

pub use winit::keyboard::KeyCode;

pub type Point = [f64; 2];

/// What a program does with its window.
pub trait Program {
    /// Called 60 times per second.
    fn tick(&mut self) {}
    fn draw(&self, on: &mut Paper);
    fn down(&mut self, _at: Point) {}
    /// Only while the button is down.
    fn drag(&mut self, _at: Point) {}
    fn up(&mut self, _at: Point) {}
    fn key(&mut self, _key: KeyCode, _down: bool, _again: bool) {}
}

/// The pixels of the window, as 0x00RRGGBB.
pub struct Paper<'a> {
    pub w: usize,
    pub h: usize,
    pub px: &'a mut [u32],
}

impl Paper<'_> {
    pub fn fill(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        let clamp = |v: f64, most: usize| v.round().clamp(0.0, most as f64) as usize;
        let (left, right) = (clamp(x, self.w), clamp(x + w, self.w));
        for row in clamp(y, self.h)..clamp(y + h, self.h) {
            self.px[row * self.w + left..row * self.w + right].fill(color);
        }
    }

    /// A disc, or a ring of that width around the radius.
    pub fn round(&mut self, at: Point, radius: f64, width: Option<f64>, color: u32) {
        let (near, far) = match width {
            Some(w) => (radius - w / 2.0, radius + w / 2.0),
            None => (-1.0, radius),
        };
        let range = |middle: f64, most: usize| {
            let from = (middle - far).floor().max(0.0) as usize;
            from..((middle + far).ceil().max(0.0) as usize + 1).min(most)
        };
        for y in range(at[1], self.h) {
            for x in range(at[0], self.w) {
                let d = (x as f64 + 0.5 - at[0]).hypot(y as f64 + 0.5 - at[1]);
                if d >= near && d <= far {
                    self.px[y * self.w + x] = color;
                }
            }
        }
    }
}

struct Runner<P> {
    title: &'static str,
    size: (u32, u32),
    program: P,
    at: Point,
    held: bool,
    next: Instant,
    shown: Option<(Rc<Window>, Surface<Rc<Window>, Rc<Window>>)>,
}

/// Shows the window until the program is killed. It has no title bar, so its picture is exactly its window.
pub fn run(title: &'static str, size: (u32, u32), program: impl Program) {
    let events = EventLoop::new().expect("no display");
    let mut runner = Runner {
        title,
        size,
        program,
        at: [0.0; 2],
        held: false,
        next: Instant::now(),
        shown: None,
    };
    events.run_app(&mut runner).expect("the window failed");
}

impl<P: Program> ApplicationHandler for Runner<P> {
    fn resumed(&mut self, on: &ActiveEventLoop) {
        let (w, h) = self.size;
        let look = Window::default_attributes()
            .with_title(self.title)
            .with_inner_size(PhysicalSize::new(w, h))
            .with_resizable(false)
            .with_decorations(false);
        let window = Rc::new(on.create_window(look).expect("no window"));
        window.focus_window();
        let context = Context::new(window.clone()).expect("no surface");
        let surface = Surface::new(&context, window.clone()).expect("no surface");
        self.shown = Some((window, surface));
    }

    fn about_to_wait(&mut self, on: &ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.next {
            self.program.tick();
            self.next = (self.next + Duration::from_micros(16_667)).max(now);
            if let Some((window, _)) = &self.shown {
                window.request_redraw();
            }
        }
        on.set_control_flow(ControlFlow::WaitUntil(self.next));
    }

    fn window_event(&mut self, on: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => on.exit(),
            WindowEvent::CursorMoved { position, .. } => {
                self.at = [position.x, position.y];
                if self.held {
                    self.program.drag(self.at);
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.held = state == ElementState::Pressed;
                match self.held {
                    true => self.program.down(self.at),
                    false => self.program.up(self.at),
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    let down = event.state == ElementState::Pressed;
                    self.program.key(key, down, event.repeat);
                }
            }
            WindowEvent::RedrawRequested => {
                let Some((window, surface)) = &mut self.shown else {
                    return;
                };
                let size = window.inner_size();
                let (Some(w), Some(h)) =
                    (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                else {
                    return;
                };
                surface.resize(w, h).expect("no surface");
                let mut px = surface.buffer_mut().expect("no surface");
                self.program.draw(&mut Paper {
                    w: size.width as usize,
                    h: size.height as usize,
                    px: &mut px,
                });
                px.present().expect("no surface");
            }
            _ => {}
        }
    }
}

/// Everything that happened, written to a file as soon as it happens.
pub struct Score {
    file: String,
    all: Vec<serde_json::Value>,
}

impl Score {
    pub fn new(file: String) -> Self {
        Self { file, all: vec![] }
    }

    pub fn write(&mut self, all: Vec<serde_json::Value>) {
        self.all = all;
        // Through another name, so a reader never finds half a file.
        let half = format!("{}.half", self.file);
        let text = serde_json::to_vec(&self.all).unwrap_or_default();
        if std::fs::write(&half, text).is_ok() {
            let _ = std::fs::rename(&half, &self.file);
        }
    }

    pub fn add(&mut self, mut what: serde_json::Value) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        what["time"] = now.map_or(0.0, |d| d.as_secs_f64()).into();
        let mut all = std::mem::take(&mut self.all);
        all.push(what);
        self.write(all);
    }
}
