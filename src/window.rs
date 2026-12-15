// SPDX-License-Identifier: AGPL-3.0-or-later
//! An app in a window of its own, on any Wayland desktop: GNOME, KDE, Sway, Phosh, pShellMaterial itself.
//!
//! Draws the whole page with [`Page`] into shared memory and hands it to the compositor. A mouse, a finger
//! and a keyboard work; the keyboard's layout comes from the compositor and is read with KBVM.

use crate::app::{App, Cx, Done, Item, Out};
use crate::draw::surface::Surface;
use crate::draw::text::Text;
use crate::draw::theme::Theme;
use crate::page::{Page, Tools};
use crate::pen::{Hit, What};
use crate::settings::Settings;
use std::fs::File;
use std::io::Read;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm,
    wl_shm_pool, wl_surface, wl_touch,
};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1::{self, Shape},
    wp_cursor_shape_manager_v1,
};
use wayland_protocols::xdg::decoration::zv1::client::{
    zxdg_decoration_manager_v1, zxdg_toplevel_decoration_v1,
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

/// What the window is for.
pub struct Options {
    /// A short name: the settings go in `~/.config/<id>`, and desktops find the app's icon by it.
    pub id: &'static str,
    pub title: &'static str,
    /// The app's settings before anyone changed them.
    pub defaults: serde_json::Map<String, serde_json::Value>,
}

/// Opens the window and runs the app until it is closed. `--open WHAT` hands the app something to show, and
/// `--size WIDTHxHEIGHT` chooses how large the window starts.
pub fn run(app: Box<dyn App>, o: Options) -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (mut what, mut size) = (String::new(), (420, 760));
    while let Some(a) = args.next() {
        match a.as_str() {
            "--open" => what = args.next().unwrap_or_default(),
            "--size" => {
                let v = args.next().unwrap_or_default();
                if let Some((w, h)) = v.split_once('x') {
                    size = (w.parse().unwrap_or(size.0), h.parse().unwrap_or(size.1));
                }
            }
            "-h" | "--help" => {
                println!("{} [--open WHAT] [--size WIDTHxHEIGHT]", o.id);
                return Ok(());
            }
            _ => what = a,
        }
    }

    let conn = Connection::connect_to_env().map_err(|e| format!("no Wayland desktop: {e}"))?;
    let (globals, mut queue) =
        registry_queue_init::<State>(&conn).map_err(|e| format!("Wayland: {e}"))?;
    let qh = queue.handle();
    let need = |e: wayland_client::globals::BindError| format!("the desktop lacks something: {e}");
    let compositor: wl_compositor::WlCompositor = globals.bind(&qh, 4..=6, ()).map_err(need)?;
    let shm: wl_shm::WlShm = globals.bind(&qh, 1..=1, ()).map_err(need)?;
    let wm: xdg_wm_base::XdgWmBase = globals.bind(&qh, 1..=5, ()).map_err(need)?;
    let seat: Option<wl_seat::WlSeat> = globals.bind(&qh, 1..=7, ()).ok();
    let shapes: Option<wp_cursor_shape_manager_v1::WpCursorShapeManagerV1> =
        globals.bind(&qh, 1..=1, ()).ok();
    let decorations: Option<zxdg_decoration_manager_v1::ZxdgDecorationManagerV1> =
        globals.bind(&qh, 1..=1, ()).ok();

    let surface = compositor.create_surface(&qh, ());
    let xdg = wm.get_xdg_surface(&surface, &qh, ());
    let top = xdg.get_toplevel(&qh, ());
    top.set_title(o.title.into());
    top.set_app_id(o.id.into());
    top.set_min_size(320, 400);
    let decoration = decorations.as_ref().map(|d| {
        let t = d.get_toplevel_decoration(&top, &qh, ());
        t.set_mode(zxdg_toplevel_decoration_v1::Mode::ServerSide);
        t
    });
    surface.commit();

    let config = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|_| ".".into());
    let settings = Settings::load(&config.join(o.id).join("settings.json"), o.defaults);
    let (send, jobs) = channel::<(&'static str, Done)>();
    let (wake_r, wake_w) = std::io::pipe().map_err(|e| e.to_string())?;
    let (fwd, done) = channel();
    std::thread::spawn(move || {
        let mut wake_w = wake_w;
        for j in jobs {
            if fwd.send(j).is_err() {
                break;
            }
            let _ = std::io::Write::write(&mut wake_w, &[1]);
        }
    });

    let mut st = State {
        app,
        id: o.id,
        theme: look(&settings).0,
        settings,
        text: Text::new()?,
        page: Page::default(),
        send,
        done,
        busy: 0,
        shm,
        surface,
        top,
        seat,
        shapes,
        cursor: None,
        pointer_serial: 0,
        size,
        scale: 1,
        configured: false,
        dirty: true,
        waiting: false,
        quit: false,
        buffers: vec![],
        mouse: (0.0, 0.0),
        press: None,
        keys: None,
        mods: kbvm::Components::default(),
        repeat: (25, 600),
        repeating: None,
        beat_at: None,
        seen: 0..0,
    };
    st.page.close = decoration.is_none();
    st.call(|a, cx| a.opened(&what, cx));

    let mut wake_r = wake_r;
    while !st.quit {
        queue.dispatch_pending(&mut st).map_err(|e| e.to_string())?;
        st.tick(&qh);
        queue.flush().map_err(|e| e.to_string())?;
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let mut fds = [
            libc::pollfd {
                fd: guard.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: wake_r.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let wait = st.wait();
        // SAFETY: two pollfds that live until poll returns.
        unsafe { libc::poll(fds.as_mut_ptr(), 2, wait) };
        if fds[0].revents != 0 {
            if let Err(e) = guard.read() {
                if !matches!(&e, wayland_client::backend::WaylandError::Io(io) if io.kind() == std::io::ErrorKind::WouldBlock)
                {
                    return Err(format!("Wayland: {e}"));
                }
            }
        } else {
            drop(guard);
        }
        if fds[1].revents != 0 {
            let _ = wake_r.read(&mut [0; 64]);
        }
    }
    Ok(())
}

/// The theme, from pShellMaterial's own settings where it is there, so that the app looks like the
/// shell around it; and how large text is.
fn look(own: &Settings) -> (Theme, f32) {
    let state = std::env::var("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(|_| ".".into());
    let file = state.join("pshellmaterial/settings.json");
    let shell = file
        .is_file()
        .then(|| Settings::load(&file, serde_json::Map::new()));
    let s = shell.as_ref().unwrap_or(own);
    let style = if s.str("style").is_empty() {
        "tonal"
    } else {
        s.str("style")
    };
    let font = if s.num("fontScale") > 0.0 {
        s.num("fontScale")
    } else {
        1.0
    };
    (
        Theme::new(s.seed(), s.on("dark"), style),
        font.clamp(0.8, 1.5),
    )
}

struct Buffer {
    buf: wl_buffer::WlBuffer,
    file: File,
    size: (i32, i32),
    busy: bool,
}

/// A finger or the mouse, from where it went down.
struct Press {
    touch: Option<i32>,
    from: (f32, f32),
    last: (f32, f32),
    at: Instant,
    hit: Option<Hit>,
    /// 0 still, 1 scrolls, 2 a slider, 3 sideways, 4 spent.
    way: u8,
}

struct State {
    app: Box<dyn App>,
    id: &'static str,
    settings: Settings,
    theme: Theme,
    text: Text,
    page: Page,
    send: Sender<(&'static str, Done)>,
    done: Receiver<(&'static str, Done)>,
    busy: usize,
    shm: wl_shm::WlShm,
    surface: wl_surface::WlSurface,
    top: xdg_toplevel::XdgToplevel,
    seat: Option<wl_seat::WlSeat>,
    shapes: Option<wp_cursor_shape_manager_v1::WpCursorShapeManagerV1>,
    cursor: Option<wp_cursor_shape_device_v1::WpCursorShapeDeviceV1>,
    pointer_serial: u32,
    /// In the desktop's units, and how many pixels each is.
    size: (i32, i32),
    scale: i32,
    configured: bool,
    dirty: bool,
    /// For the desktop to show the last picture before drawing another.
    waiting: bool,
    quit: bool,
    buffers: Vec<Buffer>,
    mouse: (f32, f32),
    press: Option<Press>,
    keys: Option<kbvm::lookup::LookupTable>,
    mods: kbvm::Components,
    /// Keys a second, and how long before they start.
    repeat: (i32, i32),
    repeating: Option<(u32, Instant)>,
    beat_at: Option<Instant>,
    seen: std::ops::Range<usize>,
}

const HOLD: f32 = 0.5;

impl State {
    fn k(&self) -> f32 {
        self.scale as f32
    }

    /// Calls the app, then does what it asked and shows it again.
    fn call(&mut self, f: impl FnOnce(&mut dyn App, &mut Cx)) {
        let k = self.k();
        let size = (self.size.0 as f32, self.size.1 as f32);
        let mut cx = Cx {
            cfg: &mut self.settings,
            wide: size.0 >= 700.0,
            size,
            k,
            out: vec![],
            jobs: &self.send,
            id: self.id,
            started: 0,
        };
        f(self.app.as_mut(), &mut cx);
        let out = std::mem::take(&mut cx.out);
        self.busy += cx.started;
        let v = self.app.view(&cx);
        self.page.show(v);
        for o in out {
            match o {
                Out::Close => self.quit = true,
                Out::Save(keys) => {
                    if let Err(e) = self.settings.save(&keys) {
                        eprintln!("{}: couldn't save the settings: {e}", self.id);
                    }
                }
                Out::Go(app, what) => spawn(&[app, "--open", &what]),
                Out::Open(p) => spawn(&["xdg-open", &p.to_string_lossy()]),
                Out::Run(argv) => spawn(&argv.iter().map(String::as_str).collect::<Vec<_>>()),
                Out::Note { title, body } => {
                    eprintln!("{}: {title}: {body}", self.id);
                    spawn(&["notify-send", "--app-name", self.id, &title, &body]);
                }
                Out::Focus(f) => {
                    self.page.focus = f;
                    self.page.cursor = f.and_then(|f| self.page.field(f)).map_or(0, str::len);
                }
                Out::Top => self.page.scroll = 0.0,
                Out::Reload | Out::Host(_) => {}
            }
        }
        self.dirty = true;
    }

    /// Everything that isn't a Wayland event: results of work, the beat, a held key or finger, drawing.
    fn tick(&mut self, qh: &QueueHandle<State>) {
        while let Ok((_, r)) = self.done.try_recv() {
            self.busy = self.busy.saturating_sub(1);
            self.call(|a, cx| a.done(r, cx));
        }
        let now = Instant::now();
        match (self.app.every(), self.beat_at) {
            (Some(s), None) => self.beat_at = Some(now + Duration::from_secs_f64(s)),
            (Some(_), Some(t)) if now >= t => {
                self.beat_at = None;
                self.call(|a, cx| a.beat(cx));
            }
            (None, _) => self.beat_at = None,
            _ => {}
        }
        if let Some((key, t)) = self.repeating.filter(|r| now >= r.1) {
            let every = Duration::from_secs_f32(1.0 / self.repeat.0.max(1) as f32);
            self.repeating = Some((key, t.max(now - every) + every));
            self.key(key);
        }
        let held = self.press.as_ref().is_some_and(|p| {
            p.way == 0
                && p.at.elapsed().as_secs_f32() >= HOLD
                && matches!(
                    p.hit,
                    Some(Hit {
                        what: What::Tap(_),
                        ..
                    })
                )
        });
        if held {
            let p = self.press.as_mut().unwrap();
            p.way = 4;
            if let Some(Hit {
                what: What::Tap(m), ..
            }) = p.hit.clone()
            {
                let mut meant = false;
                self.call(|a, cx| meant = a.hold(m, cx));
                if !meant {
                    self.call(|a, cx| a.tap(m, cx));
                }
            }
        }
        self.draw(qh);
    }

    /// Milliseconds poll may wait, or -1.
    fn wait(&self) -> i32 {
        let now = Instant::now();
        let hold = self
            .press
            .as_ref()
            .filter(|p| p.way == 0)
            .map(|p| p.at + Duration::from_secs_f32(HOLD));
        [self.beat_at, self.repeating.map(|r| r.1), hold]
            .into_iter()
            .flatten()
            .map(|t| t.saturating_duration_since(now).as_millis() as i32 + 1)
            .min()
            .unwrap_or(-1)
    }

    fn draw(&mut self, qh: &QueueHandle<State>) {
        if !self.configured || self.waiting || !self.dirty {
            return;
        }
        let (w, h) = (self.size.0 * self.scale, self.size.1 * self.scale);
        let mut s = Surface::new(w, h);
        let (theme, font) = look(&self.settings);
        self.theme = theme;
        let k = self.k();
        self.page.draw(
            &mut s,
            Tools {
                text: &mut self.text,
                theme: &self.theme,
                k,
                f: k * font,
            },
        );
        let shown = self.page.shown.clone();
        if shown != self.seen {
            self.seen = shown.clone();
            self.call(|a, cx| a.seen(shown, cx));
        }
        self.dirty = false;
        self.buffers.retain(|b| b.busy || b.size == (w, h));
        let free = match self.buffers.iter().position(|b| !b.busy) {
            Some(i) => i,
            None => match self.buffer(w, h, qh) {
                Ok(b) => {
                    self.buffers.push(b);
                    self.buffers.len() - 1
                }
                Err(e) => {
                    eprintln!("{}: no memory for the picture: {e}", self.id);
                    return;
                }
            },
        };
        let bytes: Vec<u8> = s.px.iter().flat_map(|p| p.to_le_bytes()).collect();
        let b = &mut self.buffers[free];
        if b.file.write_all_at(&bytes, 0).is_err() {
            return;
        }
        b.busy = true;
        self.surface.set_buffer_scale(self.scale);
        self.surface.attach(Some(&b.buf), 0, 0);
        self.surface.damage_buffer(0, 0, w, h);
        self.surface.frame(qh, ());
        self.surface.commit();
        self.waiting = true;
    }

    fn buffer(&self, w: i32, h: i32, qh: &QueueHandle<State>) -> std::io::Result<Buffer> {
        let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
        let path = PathBuf::from(dir).join(format!("{}-{}-{w}x{h}", self.id, std::process::id()));
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        let _ = std::fs::remove_file(&path);
        file.set_len((w * h * 4) as u64)?;
        let pool = self.shm.create_pool(file.as_fd(), w * h * 4, qh, ());
        let n = self.buffers.len();
        let buf = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Xrgb8888, qh, n);
        pool.destroy();
        Ok(Buffer {
            buf,
            file,
            size: (w, h),
            busy: false,
        })
    }

    fn shape(&self, s: Shape) {
        if let Some(c) = &self.cursor {
            c.set_shape(self.pointer_serial, s);
        }
    }

    fn down(&mut self, touch: Option<i32>, x: f32, y: f32, serial: u32) {
        let k = self.k();
        if self.page.close_at.is_some_and(|r| r.has(x * k, y * k)) {
            self.quit = true;
            return;
        }
        let hit = self.page.at(x * k, y * k).cloned();
        if let (Some(seat), None) = (&self.seat, &hit) {
            // Without the desktop's own frame, the title moves the window and the edges resize it.
            if self.page.close {
                let (w, h, e) = (self.size.0 as f32, self.size.1 as f32, 8.0);
                use xdg_toplevel::ResizeEdge as R;
                let edge = match (x < e, x > w - e, y < e, y > h - e) {
                    (true, _, true, _) => Some(R::TopLeft),
                    (_, true, true, _) => Some(R::TopRight),
                    (true, _, _, true) => Some(R::BottomLeft),
                    (_, true, _, true) => Some(R::BottomRight),
                    (true, ..) => Some(R::Left),
                    (_, true, ..) => Some(R::Right),
                    (_, _, true, _) => Some(R::Top),
                    (.., true) => Some(R::Bottom),
                    _ => None,
                };
                if let Some(edge) = edge {
                    return self.top.resize(seat, serial, edge);
                }
                if y < 64.0 {
                    return self.top._move(seat, serial);
                }
            }
        }
        let slide = matches!(
            hit,
            Some(Hit {
                what: What::Slide(_),
                ..
            })
        );
        self.press = Some(Press {
            touch,
            from: (x, y),
            last: (x, y),
            at: Instant::now(),
            hit,
            way: if slide { 2 } else { 0 },
        });
        if slide {
            self.slide(x, false);
        }
    }

    fn moved(&mut self, touch: Option<i32>, x: f32, y: f32) {
        let Some(p) = self.press.as_mut().filter(|p| p.touch == touch) else {
            if touch.is_none() {
                let k = self.k();
                let s = match self.page.at(x * k, y * k).map(|h| &h.what) {
                    Some(What::Field(_)) => Shape::Text,
                    Some(What::Tap(_) | What::Slide(_) | What::Back) => Shape::Pointer,
                    _ => Shape::Default,
                };
                self.shape(s);
            }
            return;
        };
        let (dx, dy) = (x - p.from.0, y - p.from.1);
        if p.way == 0 && dx.hypot(dy) > 8.0 {
            p.way = if self.page.view.picture.is_some() && dx.abs() > dy.abs() {
                3
            } else {
                1
            };
        }
        let step = p.last.1 - y;
        p.last = (x, y);
        match p.way {
            1 => {
                let k = self.k();
                self.dirty |= self.page.scroll_by(step * k, x * k);
            }
            2 => self.slide(x, false),
            _ => {}
        }
    }

    fn up(&mut self, touch: Option<i32>) {
        let Some(p) = self.press.take_if(|p| p.touch == touch) else {
            return;
        };
        match p.way {
            0 => {
                if let Some(h) = p.hit {
                    self.activate(h);
                }
            }
            2 => {
                self.press = Some(p);
                self.slide(self.press.as_ref().unwrap().last.0, true);
                self.press = None;
            }
            3 => {
                let dx = p.last.0 - p.from.0;
                if dx.abs() > 60.0 {
                    let by = if dx < 0.0 { 1 } else { -1 };
                    self.call(|a, cx| a.swipe(by, cx));
                }
            }
            _ => {}
        }
    }

    fn slide(&mut self, x: f32, up: bool) {
        let Some(Hit {
            what: What::Slide(m),
            r,
            ..
        }) = self.press.as_ref().and_then(|p| p.hit.clone())
        else {
            return;
        };
        let v = ((x * self.k() - r.x as f32 - r.h as f32 / 2.0) / (r.w - r.h).max(1) as f32)
            .clamp(0.0, 1.0);
        self.call(|a, cx| a.slide(m, v, up, cx));
    }

    fn activate(&mut self, h: Hit) {
        match h.what {
            What::Tap(m) => self.call(|a, cx| a.tap(m, cx)),
            What::Field(id) => {
                self.page.focus = Some(id);
                self.page.cursor = self.page.field(id).map_or(0, str::len);
                self.dirty = true;
            }
            What::Back | What::Leave => self.back(),
            What::Slide(_) | What::Wall => {}
        }
    }

    fn back(&mut self) {
        self.call(|a, cx| {
            a.back(cx);
        });
    }

    /// A key went down, or is still down.
    fn key(&mut self, code: u32) {
        let Some(table) = &self.keys else { return };
        let mods = self.mods.mods;
        let ctrl = mods.0 & kbvm::ModifierMask::CONTROL.0 != 0;
        let alt = mods.0 & kbvm::ModifierMask::ALT.0 != 0;
        let found: Vec<(u32, Option<char>)> = table
            .lookup(self.mods.group, mods, kbvm::Keycode::from_evdev(code))
            .into_iter()
            .map(|p| (p.keysym().0, p.char()))
            .collect();
        for (sym, ch) in found {
            self.sym(sym, ch, ctrl, alt);
        }
    }

    fn sym(&mut self, sym: u32, ch: Option<char>, ctrl: bool, alt: bool) {
        const BACKSPACE: u32 = 0xff08;
        const RETURN: u32 = 0xff0d;
        const ESCAPE: u32 = 0xff1b;
        const HOME: u32 = 0xff50;
        const LEFT: u32 = 0xff51;
        const UP: u32 = 0xff52;
        const RIGHT: u32 = 0xff53;
        const DOWN: u32 = 0xff54;
        const PAGE_UP: u32 = 0xff55;
        const PAGE_DOWN: u32 = 0xff56;
        const END: u32 = 0xff57;
        const ENTER: u32 = 0xff8d;
        const DELETE: u32 = 0xffff;
        if ctrl && matches!(ch, Some('q' | 'w')) {
            self.quit = true;
            return;
        }
        if sym == ESCAPE || (alt && sym == LEFT) {
            if self.page.focus.take().is_some() {
                self.dirty = true;
            } else {
                self.back();
            }
            return;
        }
        let Some(id) = self.page.focus else {
            let k = self.k();
            let page = self.page.viewport.h as f32 * 0.9;
            let by = match sym {
                UP => -48.0 * k,
                DOWN => 48.0 * k,
                PAGE_UP => -page,
                PAGE_DOWN => page,
                HOME => -1e9,
                END => 1e9,
                _ => return,
            };
            let x = self.page.viewport.x as f32 + 1.0;
            self.dirty |= self.page.scroll_by(by, x);
            return;
        };
        let mut t = self.page.field(id).unwrap_or("").to_string();
        let mut at = self.page.cursor.min(t.len());
        while !t.is_char_boundary(at) {
            at -= 1;
        }
        let before = |t: &str, at: usize| t[..at].chars().next_back().map_or(0, char::len_utf8);
        let after = |t: &str, at: usize| t[at..].chars().next().map_or(0, char::len_utf8);
        let changed = match sym {
            BACKSPACE if at > 0 => {
                let n = before(&t, at);
                t.replace_range(at - n..at, "");
                at -= n;
                true
            }
            DELETE if at < t.len() => {
                let n = after(&t, at);
                t.replace_range(at..at + n, "");
                true
            }
            LEFT => {
                at -= before(&t, at);
                false
            }
            RIGHT => {
                at += after(&t, at);
                false
            }
            HOME | UP => {
                at = 0;
                false
            }
            END | DOWN => {
                at = t.len();
                false
            }
            RETURN | ENTER if !self.lines(id) => {
                self.call(|a, cx| a.enter(id, cx));
                return;
            }
            RETURN | ENTER => {
                t.insert(at, '\n');
                at += 1;
                true
            }
            _ => match ch.filter(|c| !c.is_control() && !ctrl) {
                Some(c) => {
                    t.insert(at, c);
                    at += c.len_utf8();
                    true
                }
                None => return,
            },
        };
        self.page.cursor = at;
        self.dirty = true;
        if changed {
            self.call(|a, cx| a.text(id, t, cx));
        }
    }

    /// Whether Enter starts a new line in this field.
    fn lines(&self, id: u16) -> bool {
        let v = &self.page.view;
        let dialog = v.dialog.iter().flat_map(|d| &d.body);
        v.body
            .iter()
            .chain(&v.side)
            .chain(dialog)
            .any(|i| matches!(i, Item::Field { id: f, lines, .. } if *f == id && *lines > 1))
    }
}

fn spawn(argv: &[&str]) {
    let Some((first, rest)) = argv.split_first() else {
        return;
    };
    if let Err(e) = std::process::Command::new(first).args(rest).spawn() {
        eprintln!("couldn't start {first}: {e}");
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wp_cursor_shape_manager_v1::WpCursorShapeManagerV1);
delegate_noop!(State: ignore wp_cursor_shape_device_v1::WpCursorShapeDeviceV1);
delegate_noop!(State: ignore zxdg_decoration_manager_v1::ZxdgDecorationManagerV1);

impl Dispatch<wl_buffer::WlBuffer, usize> for State {
    fn event(
        st: &mut Self,
        buf: &wl_buffer::WlBuffer,
        e: wl_buffer::Event,
        _: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = e {
            match st.buffers.iter_mut().find(|b| &b.buf == buf) {
                Some(b) => b.busy = false,
                None => buf.destroy(),
            }
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for State {
    fn event(
        st: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        st.waiting = false;
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for State {
    fn event(
        st: &mut Self,
        _: &wl_surface::WlSurface,
        e: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_surface::Event::PreferredBufferScale { factor } = e {
            if factor != st.scale && factor > 0 {
                st.scale = factor;
                st.dirty = true;
            }
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        wm: &xdg_wm_base::XdgWmBase,
        e: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            wm.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        st: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        e: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = e {
            xdg.ack_configure(serial);
            st.configured = true;
            st.dirty = true;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(
        st: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        e: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            xdg_toplevel::Event::Configure { width, height, .. } if width > 0 && height > 0 => {
                if (width, height) != st.size {
                    let wide = |w: i32| w >= 700;
                    let again = wide(width) != wide(st.size.0);
                    st.size = (width, height);
                    st.dirty = true;
                    if again {
                        // Room for a side, or none any more.
                        st.call(|_, _| {});
                    }
                }
            }
            xdg_toplevel::Event::Close => st.quit = true,
            _ => {}
        }
    }
}

impl Dispatch<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1, ()> for State {
    fn event(
        st: &mut Self,
        _: &zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1,
        e: zxdg_toplevel_decoration_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_toplevel_decoration_v1::Event::Configure { mode } = e {
            let own = mode != WEnum::Value(zxdg_toplevel_decoration_v1::Mode::ServerSide);
            if own != st.page.close {
                st.page.close = own;
                st.dirty = true;
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        st: &mut Self,
        seat: &wl_seat::WlSeat,
        e: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = e
        {
            if c.contains(wl_seat::Capability::Pointer) && st.cursor.is_none() {
                let p = seat.get_pointer(qh, ());
                st.cursor = st.shapes.as_ref().map(|s| s.get_pointer(&p, qh, ()));
            }
            if c.contains(wl_seat::Capability::Keyboard) {
                seat.get_keyboard(qh, ());
            }
            if c.contains(wl_seat::Capability::Touch) {
                seat.get_touch(qh, ());
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        st: &mut Self,
        _: &wl_pointer::WlPointer,
        e: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_pointer::Event as E;
        match e {
            E::Enter {
                serial,
                surface_x,
                surface_y,
                ..
            } => {
                st.pointer_serial = serial;
                st.mouse = (surface_x as f32, surface_y as f32);
                st.shape(Shape::Default);
            }
            E::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                st.mouse = (surface_x as f32, surface_y as f32);
                st.moved(None, st.mouse.0, st.mouse.1);
            }
            E::Button {
                serial,
                button: 0x110,
                state: WEnum::Value(s),
                ..
            } => match s {
                wl_pointer::ButtonState::Pressed => st.down(None, st.mouse.0, st.mouse.1, serial),
                _ => st.up(None),
            },
            E::Button {
                button: 0x116 | 0x113,
                state: WEnum::Value(wl_pointer::ButtonState::Pressed),
                ..
            } => st.back(),
            E::Axis {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
                ..
            } => {
                let k = st.k();
                st.dirty |= st.page.scroll_by(value as f32 * 2.0 * k, st.mouse.0 * k);
            }
            E::Leave { .. } => {
                if st
                    .press
                    .as_ref()
                    .is_some_and(|p| p.touch.is_none() && p.way != 2)
                {
                    st.press = None;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_touch::WlTouch, ()> for State {
    fn event(
        st: &mut Self,
        _: &wl_touch::WlTouch,
        e: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_touch::Event as E;
        match e {
            E::Down {
                serial, id, x, y, ..
            } if st.press.is_none() => st.down(Some(id), x as f32, y as f32, serial),
            E::Motion { id, x, y, .. } => st.moved(Some(id), x as f32, y as f32),
            E::Up { id, .. } => st.up(Some(id)),
            E::Cancel => st.press = None,
            _ => {}
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        st: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        e: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_keyboard::Event as E;
        match e {
            E::Keymap { fd, size, .. } => {
                let mut map = vec![0; size as usize];
                let read = File::from(fd).read_exact_at(&mut map, 0);
                let map = map.split(|&b| b == 0).next().unwrap_or(&[]);
                // Where layouts are on most systems: KBVM's own default is the folder of the computer
                // that built it, which may be another one.
                let mut ctx = kbvm::xkb::Context::builder();
                for p in [
                    "/usr/share/X11/xkb",
                    "/usr/local/share/X11/xkb",
                    "/run/current-system/sw/share/X11/xkb",
                ] {
                    ctx.append_path(p);
                }
                let ctx = ctx.build();
                st.keys = read.ok().and_then(|_| {
                    ctx.keymap_from_bytes(kbvm::xkb::diagnostic::WriteToLog, None, map)
                        .ok()
                        .map(|k| k.to_builder().build_lookup_table())
                });
                if st.keys.is_none() {
                    eprintln!("{}: couldn't read the keyboard's layout", st.id);
                }
            }
            E::Key {
                key,
                state: WEnum::Value(s),
                ..
            } => {
                if s == wl_keyboard::KeyState::Pressed {
                    st.key(key);
                    let delay = Duration::from_millis(st.repeat.1.max(0) as u64);
                    st.repeating = (st.repeat.0 > 0).then(|| (key, Instant::now() + delay));
                } else if st.repeating.is_some_and(|r| r.0 == key) {
                    st.repeating = None;
                }
            }
            E::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                let m = &mut st.mods;
                m.mods_pressed = kbvm::ModifierMask(mods_depressed);
                m.mods_latched = kbvm::ModifierMask(mods_latched);
                m.mods_locked = kbvm::ModifierMask(mods_locked);
                m.group_locked = kbvm::GroupIndex(group);
                m.update_effective();
            }
            E::RepeatInfo { rate, delay } => st.repeat = (rate, delay),
            E::Leave { .. } => st.repeating = None,
            _ => {}
        }
    }
}
