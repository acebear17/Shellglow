// SPDX-License-Identifier: GPL-3.0-only
//! The whole window, drawn into memory: keys go in as a person presses them and what is drawn comes out.
//! With `SHELLGLOW_EDITOR_SHOTS` set to a folder, pictures of the screens are kept there.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use crate::window::{EditorApi, EditorColors, Look, Theme};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Key, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{LogicalPosition, PhysicalSize, Rgb8Pixel, SharedString};
use std::time::Instant;

struct Offscreen(Rc<MinimalSoftwareWindow>, Instant);

impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.1.elapsed()
    }
}

struct Bench {
    demo: Rc<Demo>,
    window: Rc<MinimalSoftwareWindow>,
    pixels: RefCell<Vec<Rgb8Pixel>>,
    size: (u32, u32),
}

impl Bench {
    fn new(width: u32, height: u32, scale: f32) -> Self {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        slint::platform::set_platform(Box::new(Offscreen(window.clone(), Instant::now()))).unwrap();
        let demo = Demo::new(None).unwrap();
        window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
        window.set_size(PhysicalSize::new(width, height));
        demo.app.show().unwrap();
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        let b = Self {
            demo,
            window,
            pixels: RefCell::new(vec![Rgb8Pixel::default(); (width * height) as usize]),
            size: (width, height),
        };
        b.turn();
        b
    }

    /// One turn of the event loop: timers, then drawing.
    fn turn(&self) {
        for _ in 0..3 {
            slint::platform::update_timers_and_animations();
            self.window.draw_if_needed(|r| {
                r.render(&mut self.pixels.borrow_mut(), self.size.0 as usize);
            });
        }
    }

    /// Turns until something holds, or too long has passed.
    fn until(&self, what: &str, f: impl Fn(&Self) -> bool) {
        let from = Instant::now();
        while !f(self) {
            assert!(from.elapsed() < Duration::from_secs(20), "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
            self.turn();
        }
        self.turn();
    }

    fn press(&self, text: impl Into<SharedString>) {
        let text = text.into();
        self.window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        self.window.dispatch_event(WindowEvent::KeyReleased { text });
        self.turn();
    }

    fn chord(&self, held: &[Key], text: &str) {
        for k in held {
            self.window.dispatch_event(WindowEvent::KeyPressed { text: (*k).into() });
        }
        self.press(text);
        for k in held.iter().rev() {
            self.window.dispatch_event(WindowEvent::KeyReleased { text: (*k).into() });
        }
        self.turn();
    }

    fn type_text(&self, t: &str) {
        for c in t.chars() {
            self.press(SharedString::from(c));
        }
    }

    fn click(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        self.window.dispatch_event(WindowEvent::PointerMoved { position });
        self.window.dispatch_event(WindowEvent::PointerPressed { position, button });
        self.window.dispatch_event(WindowEvent::PointerReleased { position, button });
        self.turn();
    }

    fn text(&self, id: &str) -> String {
        self.demo.hub.with_editor(id, |e| e.document().text().to_string()).unwrap()
    }

    fn shot(&self, name: &str) {
        self.turn();
        let Some(dir) = std::env::var_os("SHELLGLOW_EDITOR_SHOTS") else { return };
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
        let mut e = png::Encoder::new(std::io::BufWriter::new(file), self.size.0, self.size.1);
        e.set_color(png::ColorType::Rgb);
        let bytes: Vec<u8> = self.pixels.borrow().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        e.write_header().unwrap().write_image_data(&bytes).unwrap();
    }

    fn edit(&self, text: &str) -> String {
        let id = self.demo.add_document(Document::from_text("note.lua", text), &[]).unwrap();
        self.turn();
        self.turn();
        id
    }
}

#[test]
fn the_samples_look_right() {
    let b = Bench::new(1180, 760, 1.0);
    b.demo.samples();
    b.turn();
    b.until("the remote file opens", |b| {
        b.demo.hub.with_editor("editor-2", |e| e.document().text().len_chars() > 0).unwrap()
    });
    b.until("problems are found", |b| {
        b.demo.app.global::<EditorApi>().get_editors().row_data(0).is_some_and(|e| e.state.warnings > 0)
    });
    b.shot("1-dark");
    b.demo.app.global::<Theme>().set_look(Look::Light);
    b.shot("2-light");
    b.demo.app.global::<Theme>().set_look(Look::Contrast);
    b.shot("3-contrast");
    b.demo.app.global::<Theme>().set_look(Look::Dark);
    for (tab, name) in [(1, "4-remote"), (2, "5-log"), (3, "6-diff"), (4, "7-hex")] {
        b.demo.app.set_tab(tab);
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(5));
            b.turn();
        }
        b.shot(name);
    }
}

#[test]
fn keys_edit_the_text() {
    let b = Bench::new(900, 500, 1.0);
    let id = b.edit("local a = 1\n");
    b.chord(&[Key::Control], SharedString::from(Key::End).as_str());
    b.type_text("if a then");
    b.press(Key::Return);
    b.type_text("print(\"é\u{4e2d}\")");
    assert_eq!(b.text(&id), "local a = 1\nif a then\n    print(\"é中\")");
    b.chord(&[Key::Control], "z");
    assert_ne!(b.text(&id), "local a = 1\nif a then\n    print(\"é中\")");
    for _ in 0..20 {
        b.chord(&[Key::Control], "z");
    }
    assert_eq!(b.text(&id), "local a = 1\n");
    for _ in 0..20 {
        b.chord(&[Key::Control], "y");
    }
    assert_eq!(b.text(&id), "local a = 1\nif a then\n    print(\"é中\")");
    // Select all and type over it: one step back brings it all back.
    b.chord(&[Key::Control], "a");
    b.press("x");
    assert_eq!(b.text(&id), "x");
    b.chord(&[Key::Control], "z");
    assert_eq!(b.text(&id), "local a = 1\nif a then\n    print(\"é中\")");
}

#[test]
fn a_click_puts_the_cursor_where_it_lands() {
    let b = Bench::new(900, 500, 1.0);
    let id = b.edit("alpha beta\ngamma delta\n");
    let e = b.demo.app.global::<EditorApi>().get_editors().row_data(0).unwrap();
    // The text starts where the cursor is drawn, under the tabs (40) and the toolbar (38).
    let (cw, ch, x0) = (e.state.cell_w as f32, e.state.cell_h as f32, e.state.caret_x as f32);
    b.click(x0 + cw * 6.0 + 1.0, 78.0 + ch * 1.5);
    b.press("X");
    assert_eq!(b.text(&id), "alpha beta\ngamma Xdelta\n");
}

#[test]
fn suggestions_come_and_are_taken() {
    let b = Bench::new(900, 500, 1.0);
    let id = b.edit("");
    b.type_text("example.fs.");
    let api = b.demo.app.global::<EditorApi>();
    b.until("suggestions", |_| api.get_editors().row_data(0).is_some_and(|e| e.hint.completing));
    b.shot("8-suggestions");
    b.type_text("wri");
    b.until("the list narrows", |_| {
        api.get_editors().row_data(0).is_some_and(|e| {
            e.hint.completing && e.hint.completions.row_data(0).is_some_and(|c| c.label == "write")
        })
    });
    b.press(Key::Return);
    assert!(b.text(&id).starts_with("example.fs.write"), "{}", b.text(&id));
    b.press(Key::Escape);
    if !b.text(&id).contains('(') {
        b.type_text("(");
    }
    b.until("the call's parameters", |_| api.get_editors().row_data(0).is_some_and(|e| e.hint.signature));
    b.shot("9-signature");
    assert!(api.get_editors().row_data(0).unwrap().hint.now.contains("path"));
}

#[test]
fn find_and_replace_from_the_keyboard() {
    let b = Bench::new(1000, 560, 1.0);
    let id = b.edit("one two one\nTwo one\n");
    b.chord(&[Key::Control], "f");
    b.type_text("one");
    let api = b.demo.app.global::<EditorApi>();
    let find = || api.get_editors().row_data(0).unwrap().find;
    b.until("matches", |_| find().count == 3);
    assert_eq!(b.text(&id), "one two one\nTwo one\n", "typing went to the find bar");
    b.press(Key::Return);
    assert!(find().current > 0);
    b.press(Key::Escape);
    assert!(!find().open);
    // The keyboard is back in the text.
    b.chord(&[Key::Control], SharedString::from(Key::Home).as_str());
    b.press("!");
    assert!(b.text(&id).starts_with('!'));
    b.chord(&[Key::Control], "z");
    b.chord(&[Key::Control], "h");
    assert!(find().replacing);
    b.demo.hub.with_editor(&id, |e| {
        e.act("find-option", "regex", 0);
        e.act("find-text", "(t)(w)o", 0);
        e.act("replace-text", "$2-$1", 0);
    });
    b.until("matches", |_| find().count == 2);
    b.shot("10-replace");
    b.demo.hub.with_editor(&id, |e| e.act("replace-all", "", 0));
    b.until("replaced", |b| b.text(&id) == "one w-t one\nw-T one\n");
    b.demo.hub.with_editor(&id, |e| e.act("run", "editor.undo", 0));
    assert_eq!(b.text(&id), "one two one\nTwo one\n");
}

#[test]
fn choosing_a_language_and_a_line() {
    let b = Bench::new(900, 500, 1.0);
    let id = b.edit("a\nb\nc\nd\n");
    b.chord(&[Key::Control], "g");
    b.type_text("3");
    b.shot("11-line");
    b.press(Key::Return);
    b.press("!");
    assert_eq!(b.text(&id), "a\nb\n!c\nd\n");
    b.demo.hub.with_editor(&id, |e| e.act("pick-open", "editor.language", 0));
    b.turn();
    b.type_text("pyth");
    b.shot("12-language");
    b.press(Key::Return);
    assert_eq!(b.demo.hub.with_editor(&id, |e| e.language().to_string()).unwrap(), "python");
}

#[test]
fn a_conflict_is_said_and_nothing_is_lost() {
    let b = Bench::new(1000, 560, 1.0);
    let store = MemoryProvider::new("a.conf", "one = 1\n");
    let id = b.demo.open("a.conf", Arc::new(store.clone()), OpenOptions::default(), &[]).unwrap();
    b.until("it opens", |b| b.text(&id) == "one = 1\n");
    b.turn();
    b.press("#");
    store.replace_externally("one = 2\n");
    b.chord(&[Key::Control], "s");
    let api = b.demo.app.global::<EditorApi>();
    b.until("the conflict", |_| api.get_editors().row_data(0).unwrap().state.banner == "conflict");
    b.shot("13-conflict");
    assert_eq!(store.bytes(), b"one = 2\n");
    assert_eq!(b.text(&id), "#one = 1\n");
    b.demo.hub.with_editor(&id, |e| e.act("banner", "overwrite", 0));
    b.until("it is written", |_| store.bytes() == b"#one = 1\n");
    b.until("nothing is unsaved", |b| b.demo.hub.unsaved().is_empty());
}

#[test]
fn closing_asks_before_anything_is_lost() {
    let b = Bench::new(900, 500, 1.0);
    let store = MemoryProvider::new("a.txt", "kept\n");
    let id = b.demo.open("a.txt", Arc::new(store.clone()), OpenOptions::default(), &[]).unwrap();
    b.until("it opens", |b| b.text(&id) == "kept\n");
    b.turn();
    b.press("x");
    assert!(!b.demo.quit(), "the window must not close");
    b.turn();
    assert!(b.demo.app.global::<EditorApi>().get_editors().row_data(0).unwrap().state.closing);
    b.shot("14-closing");
    b.press(Key::Escape);
    b.turn();
    assert_eq!(b.demo.model.row_count(), 1);
    assert!(!b.demo.quitting.get(), "staying here means the window stays too");
    b.demo.hub.with_editor(&id, |e| e.act("run", "editor.close", 0));
    b.demo.hub.with_editor(&id, |e| e.act("close", "save", 0));
    b.until("it closes", |b| b.demo.model.row_count() == 0);
    assert_eq!(store.bytes(), b"xkept\n");
}

#[test]
fn the_panel_lists_problems_and_output() {
    let b = Bench::new(1000, 600, 1.0);
    let id = b.edit("-- TODO\nexample.fs.readall(1)\ngoto x\n");
    let api = b.demo.app.global::<EditorApi>();
    b.until("problems", |_| api.get_editors().row_data(0).unwrap().state.errors == 1);
    b.demo.hub.with_editor(&id, |e| e.show_panel(PanelTab::Problems));
    b.shot("15-problems");
    assert_eq!(api.get_editors().row_data(0).unwrap().panel.lines.row_count(), 3);
    b.demo.hub.with_editor(&id, |e| e.act("panel-line", "", 2));
    assert_ne!(api.get_editors().row_data(0).unwrap().state.line, 1);
    b.demo.hub.with_editor(&id, |e| e.act("run", "demo.run", 0));
    b.shot("16-output");
    assert!(api.get_editors().row_data(0).unwrap().panel.lines.row_count() >= 3);
}

#[test]
fn a_change_is_brought_across_and_taken_back() {
    let b = Bench::new(1100, 600, 1.0);
    b.demo.compare("old", samples::OLD, "new", samples::NEW, "nginx", true);
    b.until("compared", |b| b.demo.hub.with_diff("diff-1", |d| !d.busy()).unwrap());
    let hunks = b.demo.hub.with_diff("diff-1", |d| d.result().hunks.len()).unwrap();
    b.demo.hub.with_diff("diff-1", |d| d.act("to-new", 0));
    b.until("compared again", |b| b.demo.hub.with_diff("diff-1", |d| !d.busy()).unwrap());
    let now = b.demo.hub.with_diff("diff-1", |d| d.document(Side::New).text().to_string()).unwrap();
    assert!(now.contains("worker_processes 2;"));
    assert_eq!(b.demo.hub.with_diff("diff-1", |d| d.result().hunks.len()).unwrap(), hunks - 1);
    b.demo.hub.with_diff("diff-1", |d| d.undo(Side::New));
    let back = b.demo.hub.with_diff("diff-1", |d| d.document(Side::New).text().to_string()).unwrap();
    assert_eq!(back, samples::NEW);
    b.demo.hub.with_diff("diff-1", |d| d.act("unified", 0));
    b.until("compared", |b| b.demo.hub.with_diff("diff-1", |d| !d.busy()).unwrap());
    b.shot("17-unified");
}

#[test]
fn a_denser_screen_draws_denser_rows() {
    let b = Bench::new(1800, 1000, 2.0);
    let id = b.edit(samples::SCRIPT);
    let e = b.demo.app.global::<EditorApi>().get_editors().row_data(0).unwrap();
    assert!(e.state.cell_h > 30, "{}", e.state.cell_h);
    b.shot("18-scale-2");
    let wide = e.rows.row_data(0).unwrap().size().width;
    assert!(wide > 1700, "rows as wide as the view: {wide}");
    // A click lands on what is under it: line 3, after `local `.
    let (cw, ch, x0) = (e.state.cell_w as f32, e.state.cell_h as f32, e.state.caret_x as f32);
    b.click((x0 + cw * 6.2) / 2.0, 78.0 + ch * 2.5 / 2.0);
    b.press("X");
    assert!(b.text(&id).contains("\nlocal XRETRIES"));
    let before = e.state.cell_h;
    b.window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.0 });
    b.window.set_size(PhysicalSize::new(1800, 1000));
    b.turn();
    let e = b.demo.app.global::<EditorApi>().get_editors().row_data(0).unwrap();
    assert!(e.state.cell_h < before, "the rows follow the screen's scale");
}

/// WCAG's contrast between two colours.
fn contrast(a: slint::Color, b: slint::Color) -> f64 {
    let light = |c: slint::Color| {
        let f = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.red()) + 0.7152 * f(c.green()) + 0.0722 * f(c.blue())
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn every_colour_can_be_read_in_every_look() {
    let b = Bench::new(400, 400, 1.0);
    let id = b.edit("-- x\n");
    let c = b.demo.app.global::<EditorColors>();
    let (mut seen, mut low) = (Vec::new(), Vec::new());
    for (look, least) in [(Look::Dark, 4.5), (Look::Light, 4.5), (Look::Contrast, 7.0)] {
        b.demo.app.global::<Theme>().set_look(look);
        b.turn();
        for (i, t) in c.get_tokens().iter().enumerate() {
            let r = contrast(t, c.get_ground());
            if r < least {
                low.push(format!("{look:?}: token {i} on the ground is {r:.2}"));
            }
        }
        for (what, on) in [
            ("added", c.get_added()),
            ("removed", c.get_removed()),
            ("modified", c.get_modified()),
            ("line", c.get_current_line()),
        ] {
            let r = contrast(c.get_text(), on);
            assert!(r >= least, "{look:?}: text on {what} is {r:.2}");
        }
        let on = if c.get_selection_text_on() { c.get_selection_text() } else { c.get_text() };
        assert!(contrast(on, c.get_selection()) >= least, "{look:?}: selected text");
        assert!(contrast(c.get_find_current_text(), c.get_find_current()) >= 4.5, "{look:?}: the match");
        assert!(contrast(c.get_gutter_text(), c.get_ground()) >= 3.0, "{look:?}: line numbers");
        // The rows are drawn again in the new colours.
        let image =
            b.demo.app.global::<EditorApi>().get_editors().row_data(0).unwrap().rows.row_data(1).unwrap();
        let px = image.to_rgb8().unwrap();
        let last = px.as_slice().last().copied().unwrap();
        let g = c.get_ground();
        assert_eq!((last.r, last.g, last.b), (g.red(), g.green(), g.blue()), "{look:?}: drawn again");
        seen.push(last);
    }
    assert!(low.is_empty(), "{low:#?}");
    assert_ne!(seen[0], seen[1]);
    b.demo.hub.remove_editor(&id);
}

#[test]
fn tab_can_leave_the_editor() {
    let b = Bench::new(900, 500, 1.0);
    let id = b.edit("a\n");
    b.press(Key::Tab);
    assert_ne!(b.text(&id), "a\n", "Tab indents");
    b.chord(&[Key::Control], "m");
    let before = b.text(&id);
    b.press(Key::Tab);
    assert_eq!(b.text(&id), before, "Tab moves on");
}
