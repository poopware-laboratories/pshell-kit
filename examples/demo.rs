// SPDX-License-Identifier: AGPL-3.0-or-later
//! A small app of every kind of item, in a window: `cargo run --example demo`. With `--picture FILE` it
//! draws its page into a picture instead, without a desktop.

use pshell_kit::app::{App, Cx, Item, Look, Msg, View};

#[derive(Default)]
struct Demo {
    on: bool,
    loud: f32,
    name: String,
    picked: usize,
    taps: u32,
}

impl App for Demo {
    fn view(&mut self, _: &Cx) -> View {
        let sizes = ["Small", "Medium", "Large"];
        View {
            title: "pshell-kit".into(),
            actions: vec![("search", (9, 0))],
            body: vec![
                Item::Head("Things to touch".into()),
                Item::switch(
                    "dark_mode",
                    "A switch",
                    if self.on { "On" } else { "Off" },
                    self.on,
                    (1, 0),
                ),
                Item::row(
                    "info",
                    "A row",
                    format!("Tapped {} times", self.taps),
                    (2, 0),
                ),
                Item::Slide {
                    glyph: "volume_up",
                    title: "A slider".into(),
                    shown: format!("{:.0} %", self.loud * 100.0),
                    value: self.loud,
                    msg: (3, 0),
                },
                Item::Chips {
                    title: "Chips".into(),
                    list: sizes
                        .iter()
                        .enumerate()
                        .map(|(i, s)| (s.to_string(), i == self.picked, (4, i as i64)))
                        .collect(),
                },
                Item::Head("Text".into()),
                Item::Field {
                    id: 1,
                    hint: "Your name".into(),
                    text: self.name.clone(),
                    secret: false,
                    lines: 1,
                    digits: false,
                },
                Item::text(if self.name.is_empty() {
                    "Type a name above.".to_string()
                } else {
                    format!("Hello, {}!", self.name)
                }),
                Item::Buttons(vec![
                    ("Clear".into(), Look::Tonal, (5, 0)),
                    ("Done".into(), Look::Filled, (6, 0)),
                ]),
            ],
            fab: Some(("add", (2, 0))),
            ..Default::default()
        }
    }
    fn tap(&mut self, m: Msg, cx: &mut Cx) {
        match m {
            (1, _) => self.on = !self.on,
            (2, _) => self.taps += 1,
            (4, i) => self.picked = i as usize,
            (5, _) => self.name.clear(),
            (6, _) => cx.focus(None),
            _ => {}
        }
    }
    fn slide(&mut self, _: Msg, v: f32, _: bool, _: &mut Cx) {
        self.loud = v;
    }
    fn text(&mut self, _: u16, text: String, _: &mut Cx) {
        self.name = text;
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--picture") {
        let file = args.next().unwrap_or("demo.png".into());
        let pic = pshell_kit::page::picture(
            Box::new(Demo {
                taps: 3,
                loud: 0.6,
                ..Default::default()
            }),
            (420, 760),
            2.0,
        );
        pic.save(&file).expect("saved");
        return;
    }
    let o = pshell_kit::window::Options {
        id: "pshell-kit-demo",
        title: "pshell-kit",
        defaults: Default::default(),
    };
    if let Err(e) = pshell_kit::window::run(Box::new(Demo::default()), o) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
