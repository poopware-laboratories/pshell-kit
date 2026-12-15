// SPDX-License-Identifier: AGPL-3.0-or-later
//! What an app is: it describes what it shows as a [`View`] and answers to taps. pShellMaterial lays that
//! out inside the shell; [`crate::window`] does on any other desktop. Anything slow has to go through
//! [`Cx::work`], which does it on a thread.

use crate::draw::surface::Surface;
use crate::settings::Settings;
use std::any::Any;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;

/// What was touched: a number for the kind, and which one.
pub type Msg = (u16, i64);

#[derive(Clone)]
pub struct Pic(pub Arc<Surface>);
impl PartialEq for Pic {
    fn eq(&self, o: &Pic) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Look {
    #[default]
    Plain,
    /// Only its text.
    Quiet,
    Tonal,
    Filled,
    Danger,
    /// Dim text, for what isn't part of it, such as days of the next month.
    Faint,
}

#[derive(Clone, Default, PartialEq)]
pub enum End {
    #[default]
    None,
    More,
    Switch(bool),
    Check(bool),
    Text(String),
    Buttons(Vec<(&'static str, Msg)>),
}

#[derive(Clone, Default, PartialEq)]
pub struct Row {
    pub glyph: &'static str,
    pub pic: Option<Pic>,
    pub title: String,
    pub sub: String,
    pub end: End,
    pub msg: Option<Msg>,
    pub on: bool,
    /// The text below wraps instead of ending in dots.
    pub tall: bool,
}

#[derive(Clone, Default, PartialEq)]
pub struct Cell {
    pub glyph: &'static str,
    pub pic: Option<Pic>,
    pub text: String,
    /// Below a picture or glyph, or small below the text.
    pub label: String,
    pub dots: u8,
    pub look: Look,
    pub on: bool,
    pub msg: Option<Msg>,
}

#[derive(Clone, PartialEq)]
pub enum Item {
    Head(String),
    Text {
        text: String,
        size: f32,
        dim: bool,
        middle: bool,
    },
    Row(Row),
    Slide {
        glyph: &'static str,
        title: String,
        shown: String,
        value: f32,
        msg: Msg,
    },
    Chips {
        title: String,
        list: Vec<(String, bool, Msg)>,
    },
    /// `lines` is how tall it is at least; more than one makes Enter start a new line.
    Field {
        id: u16,
        hint: String,
        text: String,
        secret: bool,
        lines: u16,
        /// Only numbers, such as a PIN: the keyboard shows a number pad.
        digits: bool,
    },
    /// `high` in dp; 0 makes them square.
    Cells {
        cols: i32,
        high: f32,
        gap: f32,
        list: Vec<Cell>,
    },
    Buttons(Vec<(String, Look, Msg)>),
    Meter(f32),
    Bubble {
        text: String,
        mine: bool,
        foot: String,
    },
    Gap(f32),
    /// A symbol on a wavy badge. `big` makes it the large picture at the start and end of the setup;
    /// "logo" there is the device's own logo.
    Art {
        glyph: &'static str,
        big: bool,
    },
    /// A large card at the top of a page: a small line, a large name and a line below.
    Hero {
        top: String,
        name: String,
        sub: String,
    },
    /// Two to a row: a symbol, what it is, a large value and maybe how full it is.
    Tiles(Vec<Tile>),
}

#[derive(Clone, Default, PartialEq)]
pub struct Tile {
    pub glyph: &'static str,
    pub title: String,
    pub value: String,
    pub meter: Option<f32>,
}
impl Item {
    pub fn text(t: impl Into<String>) -> Item {
        Item::Text {
            text: t.into(),
            size: 15.0,
            dim: true,
            middle: false,
        }
    }
    pub fn row(
        glyph: &'static str,
        title: impl Into<String>,
        sub: impl Into<String>,
        msg: Msg,
    ) -> Item {
        Item::Row(Row {
            glyph,
            title: title.into(),
            sub: sub.into(),
            msg: Some(msg),
            end: End::More,
            ..Default::default()
        })
    }
    pub fn switch(
        glyph: &'static str,
        title: impl Into<String>,
        sub: impl Into<String>,
        on: bool,
        msg: Msg,
    ) -> Item {
        Item::Row(Row {
            glyph,
            title: title.into(),
            sub: sub.into(),
            msg: Some(msg),
            end: End::Switch(on),
            tall: true,
            ..Default::default()
        })
    }
    pub fn info(glyph: &'static str, title: impl Into<String>, sub: impl Into<String>) -> Item {
        Item::Row(Row {
            glyph,
            title: title.into(),
            sub: sub.into(),
            tall: true,
            ..Default::default()
        })
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct Dialog {
    pub title: String,
    pub body: Vec<Item>,
}

#[derive(Clone, Default, PartialEq)]
pub struct View {
    pub title: String,
    pub back: bool,
    pub actions: Vec<(&'static str, Msg)>,
    pub body: Vec<Item>,
    /// Beside the body where there is room (see [`Cx::wide`]). It scrolls on its own when it is taller.
    pub side: Vec<Item>,
    /// How much of the width the side takes, in hundredths; 0 is 54.
    pub side_part: u8,
    /// Uses the whole width instead of a column that is easy to read.
    pub full: bool,
    /// Starts at the end, as conversations do.
    pub bottom: bool,
    pub fab: Option<(&'static str, Msg)>,
    pub foot: Vec<(String, Look, Msg)>,
    /// The step this is and how many there are: dots in the foot, with quiet buttons on the left.
    pub steps: (u8, u8),
    pub said: String,
    pub empty: Option<(&'static str, String)>,
    pub dialog: Option<Dialog>,
    /// One picture instead of the body, to zoom and swipe.
    pub picture: Option<Pic>,
}

pub enum Out {
    Close,
    Save(Vec<&'static str>),
    /// Something only the program around the app understands.
    Host(Box<dyn Any>),
    /// Another app, and what to show in it.
    Go(&'static str, String),
    /// Opens a file with the program for it.
    Open(PathBuf),
    Focus(Option<u16>),
    Top,
    Reload,
    Note {
        title: String,
        body: String,
    },
    Run(Vec<String>),
}

/// The name of threads that may fail without ending the program.
pub const WORK: &str = "work";
pub type Done = Box<dyn Any + Send>;

pub struct Cx<'a> {
    pub cfg: &'a mut Settings,
    /// Room for an app next to another: a tablet, or a phone on its side.
    pub wide: bool,
    /// The app's size in dp, and how many pixels one is.
    pub size: (f32, f32),
    pub k: f32,
    pub out: Vec<Out>,
    pub jobs: &'a Sender<(&'static str, Done)>,
    pub id: &'static str,
    pub started: usize,
}
impl Cx<'_> {
    pub fn close(&mut self) {
        self.out.push(Out::Close);
    }
    pub fn set(&mut self, key: &'static str, v: impl Into<serde_json::Value>) {
        self.cfg.all.insert(key.into(), v.into());
        self.out.push(Out::Save(vec![key]));
    }
    pub fn focus(&mut self, f: Option<u16>) {
        self.out.push(Out::Focus(f));
    }
    /// Does something slow on a thread and hands the result to [`App::done`].
    pub fn work<T: Any + Send>(&mut self, f: impl FnOnce() -> T + Send + 'static) {
        let (send, id) = (self.jobs.clone(), self.id);
        self.started += 1;
        let job = move || {
            // A broken file must not end the program: `()` tells the host that nothing came of it.
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
                .map_or_else(|_| Box::new(()) as Done, |r| Box::new(r));
            let _ = send.send((id, r));
        };
        if let Err(e) = std::thread::Builder::new().name(WORK.into()).spawn(job) {
            eprintln!("no thread: {e}");
        }
    }
    pub fn load(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.cfg.dir().join("apps").join(format!("{name}.json"))).ok()
    }
    pub fn store(&mut self, name: &str, text: &str) {
        if let Err(e) = write(
            &self.cfg.dir().join("apps").join(format!("{name}.json")),
            text.as_bytes(),
        ) {
            self.out.push(Out::Note {
                title: "Couldn't save".into(),
                body: e.to_string(),
            });
        }
    }
}

/// Whole or not at all.
pub fn write(p: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    write_as(p, data, 0o644)
}
/// The same, for nobody else to read.
pub fn write_private(p: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    write_as(p, data, 0o600)
}
fn write_as(p: &std::path::Path, data: &[u8], mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("new");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::File::options()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&tmp)?;
    std::io::Write::write_all(&mut f, data)?;
    f.sync_all()?; // a tablet may lose power at any time
    std::fs::rename(tmp, p)
}

#[allow(unused_variables)]
pub trait App {
    fn view(&mut self, cx: &Cx) -> View;
    fn tap(&mut self, m: Msg, cx: &mut Cx);
    /// A long press. True when it meant something.
    fn hold(&mut self, m: Msg, cx: &mut Cx) -> bool {
        false
    }
    /// A slider; `up` once the finger left it.
    fn slide(&mut self, m: Msg, v: f32, up: bool, cx: &mut Cx) {}
    fn text(&mut self, field: u16, text: String, cx: &mut Cx) {}
    fn enter(&mut self, field: u16, cx: &mut Cx) {
        cx.focus(None);
    }
    /// True when there was something to go back to inside the app.
    fn back(&mut self, cx: &mut Cx) -> bool {
        false
    }
    fn done(&mut self, r: Done, cx: &mut Cx) {}
    /// Sideways: -1 to the one before, 1 to the next.
    fn swipe(&mut self, by: i32, cx: &mut Cx) {}
    /// It came to the front, perhaps with something to show.
    fn opened(&mut self, what: &str, cx: &mut Cx) {}
    /// It isn't in front any more.
    fn left(&mut self, cx: &mut Cx) {}
    /// These items of the body are on the screen now.
    fn seen(&mut self, items: Range<usize>, cx: &mut Cx) {}
    /// Seconds between calls of `beat` while it is in front.
    fn every(&self) -> Option<f64> {
        None
    }
    fn beat(&mut self, cx: &mut Cx) {}
}
