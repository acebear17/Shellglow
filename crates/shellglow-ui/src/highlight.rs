// SPDX-License-Identifier: GPL-3.0-only
//! Keyword highlighting in the window (ADR 0054): the profile each terminal gets, the Highlighting page of
//! Settings, and its preview, drawn by the terminal's own renderer. What profiles are and who may change them is
//! the core's: `shellglow_core::terminal::highlight`.

use crate::ui::{Ui, model, strings, with_ui};
use crate::{Highlight, HlForm, HlImport, HlRule};
use shellglow_core::Error;
use shellglow_core::live::Live;
use shellglow_core::model::Options;
use shellglow_core::terminal::highlight::profiles::{
    self, Entry, Origin, Planned, Profile, Resolution, Wanted, find,
};
use shellglow_core::terminal::highlight::{Colour, Highlighter, MAX_PATTERN, Mode, Rule};
use shellglow_core::terminal::render::{Overlay, Renderer};
use shellglow_core::terminal::theme::TermTheme;
use shellglow_core::terminal::{TermOptions, Terminal};
use slint::{ComponentHandle, Image, Model, Rgb8Pixel, SharedPixelBuffer, VecModel};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// How long typing stops before what was typed is kept, and terminals are coloured with it.
const SETTLE: Duration = Duration::from_millis(400);
/// The most the preview draws of what is pasted in it.
const MOST_ROWS: usize = 60;
const MOST_TEXT: usize = 20_000;
/// How much of a file is read: one byte over what is taken, so a longer one is refused as too big.
const MOST_FILE: u64 = profiles::MAX_FILE as u64 + 1;

/// What the preview shows until something else is pasted: a little of what most profiles look for.
const SAMPLE: &str = "\
2026-03-04 10:22:31 ERROR db: connection to 10.0.4.12:5432 refused
2026-03-04 10:22:32 WARN  retrying in 5s (attempt 2 of 5)
2026-03-04 10:22:37 INFO  connected, 3 tables ready in 120ms
Interface GigabitEthernet0/1 is up, line protocol is down
BGP neighbor 2001:db8::1 state Established, MAC 00:1a:2b:3c:4d:5e
sshd[812]: Failed password for root from 203.0.113.9 port 50122
203.0.113.9 - - \"GET /index.html HTTP/1.1\" 404 153
tar --exclude=/var/cache -czf /backup/etc.tar.gz /etc
SELECT name FROM hosts WHERE id = 42;
build finished: 12 passed, 1 failed, 0 skipped";

/// A profile's highlighter; one that colours nothing when there is no such profile.
fn compiled(entries: &[Entry], id: &str) -> Highlighter {
    Highlighter::new(find(entries, id).map(|e| e.profile.rules.as_slice()).unwrap_or_default()).0
}

/// The Highlighting page as it is now.
#[derive(Default)]
pub struct Page {
    /// Profiles on offer when last looked, to notice a change made elsewhere (Undo, the organisation's file).
    entries: Vec<Entry>,
    /// Profiles as terminals were last coloured with: the page may have looked since.
    applied: Vec<Entry>,
    /// The profile shown, as being edited: what is typed is here before it is kept.
    shown: Option<Profile>,
    /// The same as it was when read: what is typed is only kept over this, never over a change made elsewhere.
    base: Option<Profile>,
    rules: Rc<VecModel<HlRule>>,
    /// The rule being edited.
    rule: Option<usize>,
    /// Something typed isn't kept yet. Each change moves `turn` on, so only the last one's timer keeps it.
    dirty: bool,
    turn: u32,
    /// Profiles from a file, waiting for what to do with each.
    incoming: Vec<Planned>,
    /// Counts the files asked for, and leaving the page: one read since is no longer waited for.
    pub reading: u32,
    /// The messages that offer to undo what was done here, gone once something else is kept.
    undo: Vec<i32>,
    sample: Option<String>,
    renderer: Option<Renderer>,
    /// The rules the renderer has, to compile them only when they change.
    previewed: Option<Vec<Rule>>,
    width: f32,
}

impl Page {
    /// Show a profile as it is kept.
    fn load(&mut self, p: Option<Profile>) {
        self.base.clone_from(&p);
        self.shown = p;
        self.dirty = false;
        self.turn = self.turn.wrapping_add(1);
    }
}

impl Ui {
    fn hl(&self) -> Highlight<'_> {
        self.app.global::<Highlight>()
    }
    fn hl_say(&self, id: &str, a: &str) -> String {
        self.hl().invoke_say(id.into(), a.into()).into()
    }
    /// A profile's name: in the person's language when it comes with Shellglow.
    fn hl_name(&self, e: &Entry) -> String {
        match e.origin {
            Origin::BuiltIn | Origin::Changed => self.hl_say(&e.profile.name, ""),
            Origin::Custom | Origin::Managed => e.profile.name.clone(),
        }
    }
    /// Why a rule can't be used, in the person's language where the reason is ours.
    fn hl_problem(&self, r: &Rule) -> String {
        let Err(why) = r.check() else { return String::new() };
        if why.starts_with("the pattern is longer than") {
            return self.hl_say("too-long", &MAX_PATTERN.to_string());
        }
        if let Some(n) = why.strip_prefix("the pattern has no group ") {
            return self.hl_say("no-group", n);
        }
        let said = self.hl_say(&why, "");
        if said == why && !why.starts_with("the pattern ") { self.hl_say("syntax", &why) } else { said }
    }

    // ---- terminals ----

    /// Whether the organisation decided the profile every terminal uses, so hosts and sessions can't.
    pub fn highlight_decided(&self) -> bool {
        let w = Wanted::from(&self.core.settings, None, None);
        w.default_locked || (w.on_locked && !w.on)
    }
    /// The id of a session's profile: its own for now, its host's, or the default.
    fn highlight_id(&self, s: &Live, o: &Options, entries: &[Entry]) -> String {
        let session = self.state.borrow().highlight_sessions.get(&s.id).cloned();
        profiles::choose(
            &Wanted::from(&self.core.settings, o.highlight.as_deref(), session.as_deref()),
            entries,
        )
    }
    /// The highlighter of a session.
    pub fn highlighter_for(&self, s: &Live, o: &Options) -> Highlighter {
        let entries = self.core.highlight_profiles();
        compiled(&entries, &self.highlight_id(s, o, &entries))
    }
    /// Colour every open terminal again, after a profile or a choice of one changed.
    pub fn rehighlight(&self) {
        let entries = self.rehighlight_these(self.core.sessions());
        self.state.borrow_mut().highlight.applied = entries;
    }
    /// Colour these terminals again. Returns the profiles it did so with.
    pub fn rehighlight_these(&self, sessions: Vec<Arc<Live>>) -> Vec<Entry> {
        let entries = self.core.highlight_profiles();
        // Terminals mostly share a profile, and compiling one takes milliseconds: once for all of them.
        let mut ready: HashMap<String, Highlighter> = HashMap::new();
        for s in sessions {
            let o = self.options_of(&s).unwrap_or_default();
            let id = self.highlight_id(&s, &o, &entries);
            let h = ready.entry(id).or_insert_with_key(|id| compiled(&entries, id)).clone();
            {
                let mut st = self.state.borrow_mut();
                let Some(v) = st.views.get_mut(&s.id) else { continue };
                v.renderer.set_highlighter(Some(h));
            }
            s.with(|t| t.mark_all_changed());
            self.paint(&s.id);
        }
        entries
    }
    /// Profiles may have changed elsewhere: terminals and the page follow, when they did.
    pub fn highlight_changed(&self) {
        let now = self.core.highlight_profiles();
        if self.state.borrow().highlight.applied != now {
            self.rehighlight();
        }
        if self.state.borrow().highlight.entries == now {
            return;
        }
        self.state.borrow_mut().highlight.entries = now;
        if !self.hl().get_shown() {
            return;
        }
        if !self.state.borrow().highlight.dirty {
            let p = self.hl_reread();
            self.state.borrow_mut().highlight.load(p);
            self.show_highlight();
        } else if self.hl_overtaken() {
            self.hl_let_go();
        } else {
            self.hl_head();
        }
    }
    /// Whether the profile being edited was changed elsewhere, by an undo for one, since it was read.
    fn hl_overtaken(&self) -> bool {
        let st = self.state.borrow();
        let p = &st.highlight;
        let id = p.shown.as_ref().map_or("", |s| s.id.as_str());
        find(&p.entries, id).map(|e| &e.profile) != p.base.as_ref()
    }
    /// What was typed is not kept over a change made elsewhere: that one is shown, and this is said.
    fn hl_let_go(&self) {
        let p = self.hl_reread();
        self.state.borrow_mut().highlight.load(p);
        self.toast(&self.hl_say("overtaken", ""), 1);
        if self.hl().get_shown() {
            self.show_highlight();
        }
    }
    /// The menu in a terminal: a profile for this session only.
    pub fn highlight_menu(&self, id: &str) {
        let Some(s) = self.core.session(id) else { return };
        let entries = self.core.highlight_profiles();
        let now = self.state.borrow().highlight_sessions.get(&s.id).cloned();
        let row = |id: &str, title: String, on: bool| crate::PlainRow {
            id: id.into(),
            title: title.into(),
            icon: if on { "check" } else { "" }.into(),
            ..Default::default()
        };
        let mut rows = vec![row("", self.hl_say("as-set", ""), now.is_none())];
        rows.extend(
            entries
                .iter()
                .map(|e| row(&e.profile.id, self.hl_name(e), now.as_deref() == Some(e.profile.id.as_str()))),
        );
        self.menu_rows(&format!("highlight:{id}"), rows);
    }
    pub fn highlight_session(&self, session: &str, profile: &str) {
        {
            let mut st = self.state.borrow_mut();
            if profile.is_empty() {
                st.highlight_sessions.remove(session);
            } else {
                st.highlight_sessions.insert(session.into(), profile.into());
            }
        }
        self.rehighlight();
    }
    /// The choices of the host editor: the default, then every profile, and one that is gone when the host still
    /// has it, so saving the host doesn't quietly change it.
    pub fn highlight_choices(&self, has: Option<&str>) -> (Vec<Option<String>>, Vec<String>) {
        let (mut ids, mut names) = (vec![None], vec![self.say("default", "", "")]);
        let entries = self.core.highlight_profiles();
        for e in &entries {
            ids.push(Some(e.profile.id.clone()));
            names.push(self.hl_name(e));
        }
        if let Some(id) = has.filter(|id| find(&entries, id).is_none()) {
            ids.push(Some(id.into()));
            names.push(self.hl_say("gone", ""));
        }
        (ids, names)
    }

    // ---- the page ----

    /// The profile shown, as kept now; the default when it is gone or none was shown.
    fn hl_reread(&self) -> Option<Profile> {
        let default = self.core.settings.text(profiles::DEFAULT);
        let st = self.state.borrow();
        let p = &st.highlight;
        let at = p.shown.as_ref().map(|s| s.id.as_str());
        at.and_then(|id| find(&p.entries, id))
            .or_else(|| find(&p.entries, &default))
            .or_else(|| find(&p.entries, "standard"))
            .map(|e| e.profile.clone())
    }
    /// The page comes into view, or goes: what was typed is kept, and a file being looked over is let go.
    pub fn highlight_page(&self, shown: bool) {
        let was = self.hl().get_shown();
        if was {
            self.highlight_keep();
        }
        self.hl().set_shown(shown);
        if !shown {
            if was {
                self.hl().set_imports(model(Vec::new()));
                let mut st = self.state.borrow_mut();
                st.highlight.incoming.clear();
                st.highlight.reading = st.highlight.reading.wrapping_add(1);
                st.highlight.renderer = None;
            }
            return;
        }
        if !was {
            self.state.borrow_mut().highlight.rule = None;
        }
        let entries = self.core.highlight_profiles();
        self.state.borrow_mut().highlight.entries = entries;
        // What couldn't be kept is still here, to try again.
        if !self.state.borrow().highlight.dirty {
            let p = self.hl_reread();
            self.state.borrow_mut().highlight.load(p);
        }
        {
            let mut st = self.state.borrow_mut();
            // Made again: the terminal's font, size or colours may have changed.
            st.highlight.renderer = None;
        }
        self.show_highlight();
    }

    /// Put everything on the page as it is.
    fn show_highlight(&self) {
        self.hl_head();
        let theme = self.hl_theme();
        let mut palette: Vec<slint::Color> = (0..16).map(|i| tone(theme.color(i))).collect();
        palette.extend([tone(theme.background), tone(theme.foreground)]);
        self.hl().set_palette(model(palette));
        self.hl_rules();
        self.hl_open_rule();
        self.hl_preview();
    }

    /// What is above the rules: the switch, the profiles, and what may be done with the one shown.
    fn hl_head(&self) {
        let set = &self.core.settings;
        let w = Wanted::from(set, None, None);
        let own = set.bool(profiles::CUSTOM);
        let st = self.state.borrow();
        let p = &st.highlight;
        let index = |id: &str| p.entries.iter().position(|e| e.profile.id == id);
        let a = self.hl();
        a.set_on(w.on);
        a.set_on_locked(w.on_locked);
        a.set_names(strings(p.entries.iter().map(|e| self.hl_name(e)).collect::<Vec<_>>()));
        a.set_default(index(&w.default).or_else(|| index("standard")).unwrap_or(0) as i32);
        a.set_default_locked(w.default_locked);
        let shown = p.shown.clone().unwrap_or_default();
        let origin = find(&p.entries, &shown.id).map_or(Origin::Custom, |e| e.origin);
        a.set_at(index(&shown.id).unwrap_or(0) as i32);
        let from = match origin {
            Origin::BuiltIn => "built-in",
            Origin::Changed => "changed",
            Origin::Custom => "custom",
            Origin::Managed if own => "managed",
            Origin::Managed => "managed-fixed",
        };
        let about = match origin {
            Origin::BuiltIn | Origin::Changed => self.hl_say(&shown.description, ""),
            Origin::Custom | Origin::Managed => shown.description.clone(),
        };
        let mut note = vec![about, self.hl_say(from, "")];
        if !own {
            note.push(self.hl_say("no-custom", ""));
        }
        note.retain(|t| !t.is_empty());
        a.set_note(note.join(" ").into());
        a.set_can_edit(own && origin != Origin::Managed && shown.id != "none");
        a.set_can_add(own);
        a.set_can_import(own && set.bool(profiles::IMPORT));
        a.set_can_export(set.bool(profiles::EXPORT) && shown.id != "none");
        a.set_can_remove(own && origin == Origin::Custom);
        let made_from_ours = shown.based_on.as_deref().is_some_and(profiles::is_built_in);
        a.set_can_restore(own && (origin == Origin::Changed || (origin == Origin::Custom && made_from_ours)));
        let sample = p.sample.as_deref().unwrap_or(SAMPLE);
        if a.get_sample() != sample {
            a.set_sample(sample.into());
        }
    }

    /// The list of rules, changed row by row so a rule being typed in keeps the keyboard.
    fn hl_rules(&self) {
        let theme = self.hl_theme();
        let rules = self.state.borrow().highlight.shown.clone().unwrap_or_default().rules;
        let rows: Vec<HlRule> = rules
            .iter()
            .map(|r| HlRule {
                name: r.name.as_str().into(),
                pattern: r.pattern.as_str().into(),
                problem: self.hl_problem(r).into(),
                on: r.enabled,
                fg: r.color.map_or(tone(theme.foreground), |c| drawn(c, &theme)),
                has_fg: r.color.is_some(),
                bg: r.background.map_or(tone(theme.background), |c| drawn(c, &theme)),
                has_bg: r.background.is_some(),
                bold: r.bold,
                italic: r.italic,
                underline: r.underline,
            })
            .collect();
        let list = self.state.borrow().highlight.rules.clone();
        if list.row_count() == rows.len() {
            for (i, r) in rows.into_iter().enumerate() {
                if list.row_data(i).as_ref() != Some(&r) {
                    list.set_row_data(i, r);
                }
            }
        } else {
            list.set_vec(rows);
        }
        self.hl().set_rules_full(rules.len() >= profiles::MAX_RULES);
        self.hl().set_most_rules(profiles::MAX_RULES as i32);
        self.hl().set_rules(list.into());
    }

    /// The rule being edited, in its fields.
    fn hl_open_rule(&self) {
        let a = self.hl();
        let rule = {
            let mut st = self.state.borrow_mut();
            let p = &mut st.highlight;
            let r = p.rule.and_then(|i| p.shown.as_ref()?.rules.get(i).cloned());
            if r.is_none() {
                p.rule = None;
            }
            p.rule.zip(r)
        };
        a.set_colour_problem("".into());
        let Some((at, r)) = rule else {
            a.set_problem("".into());
            return a.set_rule(-1);
        };
        let typed = |c: Option<Colour>| c.map(|c| c.to_string()).unwrap_or_default().into();
        a.set_form(HlForm {
            name: r.name.as_str().into(),
            description: r.description.as_str().into(),
            pattern: r.pattern.as_str().into(),
            mode: i32::from(r.mode == Mode::Literal),
            whole: r.whole_word,
            case: r.case_sensitive,
            group: if r.group == 0 { String::new() } else { r.group.to_string() }.into(),
            fg: typed(r.color),
            bg: typed(r.background),
            bold: r.bold,
            italic: r.italic,
            underline: r.underline,
            keep: r.keep_program_colours,
        });
        a.set_problem(self.hl_problem(&r).into());
        a.set_rule(at as i32);
    }

    // ---- the preview ----

    fn hl_theme(&self) -> TermTheme {
        self.theme_of(&Options::default())
    }
    /// The sample, drawn by the renderer terminals have, with the rules as they are on the page.
    fn hl_preview(&self) {
        let scale = self.app.window().scale_factor();
        let made = self.state.borrow().highlight.renderer.is_some();
        if !made {
            let r = self.renderer_of(&Options::default());
            let mut st = self.state.borrow_mut();
            (st.highlight.renderer, st.highlight.previewed) = (r, None);
        }
        let mut st = self.state.borrow_mut();
        let p = &mut st.highlight;
        let Some(r) = p.renderer.as_mut() else { return };
        let rules = p.shown.as_ref().map(|s| &s.rules);
        if p.previewed.as_ref() != rules || rules.is_none() {
            r.set_highlighter(rules.map(|r| Highlighter::new(r).0));
            p.previewed = rules.cloned();
        }
        let cols = ((p.width * scale) as usize / r.cell().0.max(1)).clamp(20, 400);
        let text: String = p.sample.as_deref().unwrap_or(SAMPLE).chars().take(MOST_TEXT).collect();
        let lines: Vec<&str> = text.lines().take(MOST_ROWS).collect();
        // No cursor: nobody types there.
        let text = format!("\x1b[?25l{}", lines.join("\r\n"));
        // As many rows as the terminal itself makes of it, wide characters and all.
        let mut t = Terminal::new(cols, MOST_ROWS, TermOptions::default());
        t.feed(text.as_bytes());
        if t.history() == 0 {
            let written = (0..MOST_ROWS).rev().find(|r| !t.row_text(*r).is_empty()).unwrap_or(0);
            let rows = written.max(t.cursor().1) + 1;
            t = Terminal::new(cols, rows, TermOptions::default());
            t.feed(text.as_bytes());
        }
        t.scroll_to_top();
        let on = Overlay {
            focused: false,
            cursor_on: false,
            bold_is_bright: self.core.settings.bool("terminal.bold_is_bright"),
        };
        let painted = r.paint(&mut t, on);
        drop(st);
        let (w, h) = painted.first().map_or((0, 0), |d| (d.width, d.height));
        let mut all = Vec::with_capacity(painted.iter().map(|d| d.rgb.len()).sum());
        for d in &painted {
            all.extend_from_slice(&d.rgb);
        }
        let height = h * painted.len() as u32;
        if all.is_empty() || all.len() != w as usize * height as usize * 3 {
            return;
        }
        let a = self.hl();
        a.set_preview_scale(scale);
        a.set_preview(Image::from_rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(&all, w, height)));
    }
    pub fn highlight_room(&self, width: f32) {
        if width < 1.0 || (self.state.borrow().highlight.width - width).abs() < 1.0 {
            return;
        }
        self.state.borrow_mut().highlight.width = width;
        if self.hl().get_shown() {
            self.hl_preview();
        }
    }
    pub fn highlight_sample(&self) {
        self.state.borrow_mut().highlight.sample = Some(self.hl().get_sample().into());
        self.hl_preview();
    }
    pub fn highlight_sample_back(&self) {
        self.state.borrow_mut().highlight.sample = None;
        self.hl().set_sample(SAMPLE.into());
        self.hl_preview();
    }

    // ---- changes ----

    /// Keep what was changed on the page, and colour terminals with it. False when it couldn't be, and what was
    /// about to happen to the profile shouldn't.
    pub fn highlight_keep(&self) -> bool {
        let p = {
            let st = self.state.borrow();
            if !st.highlight.dirty {
                return true;
            }
            st.highlight.shown.clone()
        };
        let Some(p) = p else { return true };
        let entries = self.core.highlight_profiles();
        self.state.borrow_mut().highlight.entries = entries;
        if self.hl_overtaken() {
            self.hl_let_go();
            return false;
        }
        let id = p.id.clone();
        if let Err(e) = profiles::save(&self.core.store, &self.core.settings, p) {
            self.toast_error(&e);
            // Refused, it never will be kept. Otherwise it stays, to try again.
            let refused = matches!(e, Error::Denied(_) | Error::Invalid(_));
            if refused {
                self.state.borrow_mut().highlight.dirty = false;
            }
            return refused;
        }
        let entries = self.core.highlight_profiles();
        {
            let mut st = self.state.borrow_mut();
            let p = &mut st.highlight;
            p.dirty = false;
            p.base = find(&entries, &id).map(|e| e.profile.clone());
            p.entries = entries;
        }
        self.hl_no_undo();
        self.rehighlight();
        true
    }
    /// Something was kept: undoing what was done before would take it away too, so that is no longer offered.
    fn hl_no_undo(&self) {
        let offered = std::mem::take(&mut self.state.borrow_mut().highlight.undo);
        for n in offered {
            self.close_toast(n);
        }
    }
    /// Say what was done, and offer to undo it until something else is kept.
    fn hl_toast_undo(&self, text: &str, change: Option<u64>) {
        self.toast_undo(text, change);
        let mut st = self.state.borrow_mut();
        let n = st.next;
        st.highlight.undo.push(n);
    }
    /// The rules on the page changed: shown at once, kept when `now` or once typing stops.
    fn hl_edit(&self, now: bool, change: impl FnOnce(&mut Vec<Rule>, &mut Option<usize>)) {
        if !self.hl().get_can_edit() {
            return;
        }
        let turn = {
            let mut st = self.state.borrow_mut();
            let p = &mut st.highlight;
            let Some(s) = p.shown.as_mut() else { return };
            change(&mut s.rules, &mut p.rule);
            p.dirty = true;
            p.turn = p.turn.wrapping_add(1);
            p.turn
        };
        if now {
            self.highlight_keep();
            return self.show_highlight();
        }
        self.hl_rules();
        self.hl_preview();
        slint::Timer::single_shot(SETTLE, move || {
            with_ui(|ui| {
                let last = ui.state.borrow().highlight.turn == turn;
                if last {
                    ui.highlight_keep();
                    // A built-in profile is now a changed one. The fields stay as typed, half a colour included.
                    ui.hl_head();
                }
            });
        });
    }

    pub fn highlight_turn(&self, on: bool) {
        self.set_setting(profiles::ON, if on { "true" } else { "false" });
    }
    pub fn highlight_default(&self, i: i32) {
        if let Some(id) = self.hl_id(i) {
            self.set_setting(profiles::DEFAULT, &id);
        }
    }
    fn hl_id(&self, i: i32) -> Option<String> {
        let st = self.state.borrow();
        st.highlight.entries.get(usize::try_from(i).ok()?).map(|e| e.profile.id.clone())
    }
    pub fn highlight_pick(&self, i: i32) {
        let id = self.hl_id(i);
        if !self.highlight_keep() {
            // The profile shown stays the one picked.
            return self.hl_head();
        }
        if let Some(id) = id {
            self.hl_show(&id);
        }
    }
    /// Show a profile on the page, read anew.
    fn hl_show(&self, id: &str) {
        let entries = self.core.highlight_profiles();
        {
            let mut st = self.state.borrow_mut();
            let p = &mut st.highlight;
            p.load(find(&entries, id).map(|e| e.profile.clone()));
            p.entries = entries;
            p.rule = None;
        }
        // Gone: the default instead.
        let p = self.hl_reread();
        self.state.borrow_mut().highlight.load(p);
        self.show_highlight();
    }
    /// A profile was kept, or wasn't: show it, or say why.
    fn hl_done(&self, r: shellglow_core::Result<String>) {
        match r {
            Ok(id) => {
                self.hl_no_undo();
                self.hl_show(&id);
                self.rehighlight();
            }
            Err(e) => self.toast_error(&e),
        }
    }
    fn hl_ask_name(&self, was: &str, then: impl FnOnce(&Ui, String) + 'static) {
        self.prompt(
            &self.hl_say("name-title", ""),
            &self.hl_say("name-note", ""),
            Some(was),
            &self.hl_say("save", ""),
            false,
            Box::new(move |ui, yes, name| {
                let name = name.trim().to_string();
                if yes && !name.is_empty() {
                    then(ui, name);
                }
            }),
        );
    }
    pub fn highlight_new(&self) {
        if !self.highlight_keep() {
            return;
        }
        let name = profiles::free_name(&self.hl_say("new-name", ""), &self.core.highlight_profiles());
        self.hl_ask_name(&name, |ui, name| {
            let name = profiles::free_name(&name, &ui.core.highlight_profiles());
            let p = Profile { name, ..Default::default() };
            ui.hl_done(profiles::save(&ui.core.store, &ui.core.settings, p));
        });
    }
    pub fn highlight_duplicate(&self) {
        if !self.highlight_keep() {
            return;
        }
        let entries = self.core.highlight_profiles();
        let Some(id) = self.state.borrow().highlight.shown.as_ref().map(|p| p.id.clone()) else { return };
        let Some(name) = find(&entries, &id).map(|e| self.hl_name(e)) else { return };
        // A translated name is free where the English one isn't: a copy gets a number all the same.
        let free = profiles::free_name(&name, &entries);
        let free = if free == name { profiles::free_name(&format!("{name} (2)"), &entries) } else { free };
        self.hl_ask_name(&free, move |ui, name| {
            let entries = ui.core.highlight_profiles();
            ui.hl_done(profiles::duplicate(&ui.core.store, &ui.core.settings, &entries, &id, &name));
        });
    }
    pub fn highlight_rename(&self) {
        if !self.highlight_keep() {
            return;
        }
        let Some(p) = self.state.borrow().highlight.shown.clone() else { return };
        let was = p.name.clone();
        self.hl_ask_name(&was, move |ui, name| {
            // As it is kept now: an undo may have changed it since the question was asked.
            let (this, others): (Vec<Entry>, Vec<Entry>) =
                ui.core.highlight_profiles().into_iter().partition(|e| e.profile.id == p.id);
            let Some(now) = this.into_iter().next() else {
                return ui.hl_done(Err(Error::NotFound(p.name)));
            };
            let p = Profile { name: profiles::free_name(&name, &others), ..now.profile };
            ui.hl_done(profiles::save(&ui.core.store, &ui.core.settings, p));
        });
    }
    pub fn highlight_remove(&self) {
        if !self.highlight_keep() {
            return;
        }
        let Some(p) = self.state.borrow().highlight.shown.clone() else { return };
        match profiles::remove(&self.core.store, &self.core.settings, &p.id) {
            Ok(change) => {
                self.hl_show("");
                self.rehighlight();
                self.hl_toast_undo(&self.hl_say("deleted", &p.name), change);
            }
            Err(e) => self.toast_error(&e),
        }
    }
    pub fn highlight_restore(&self) {
        if !self.highlight_keep() {
            return;
        }
        let (id, name) = {
            let st = self.state.borrow();
            let Some(p) = &st.highlight.shown else { return };
            let Some(e) = find(&st.highlight.entries, &p.id) else { return };
            (p.id.clone(), self.hl_name(e))
        };
        self.prompt(
            &self.hl_say("restore-title", &name),
            &self.hl_say("restore-note", ""),
            None,
            &self.hl_say("restore", ""),
            true,
            Box::new(move |ui, yes, _| {
                if yes {
                    ui.hl_done(profiles::restore(&ui.core.store, &ui.core.settings, &id).map(|()| id));
                }
            }),
        );
    }

    // ---- rules ----

    pub fn highlight_rule_pick(&self, i: i32) {
        if !self.highlight_keep() {
            return;
        }
        self.state.borrow_mut().highlight.rule = usize::try_from(i).ok();
        self.show_highlight();
    }
    pub fn highlight_rule_add(&self) {
        let name = self.hl_say("new-rule", "");
        self.hl_edit(true, |rules, at| {
            if rules.len() < profiles::MAX_RULES {
                // Yellow, until another colour is picked. Its empty pattern is said beside it.
                rules.push(Rule::new(&name, "", 3));
                *at = Some(rules.len() - 1);
            }
        });
    }
    pub fn highlight_rule_remove(&self, i: i32) {
        let Ok(i) = usize::try_from(i) else { return };
        self.hl_edit(true, |rules, at| {
            if i < rules.len() {
                rules.remove(i);
                *at = at.filter(|a| *a != i).map(|a| if a > i { a - 1 } else { a });
            }
        });
    }
    pub fn highlight_rule_move(&self, i: i32, by: i32) {
        let (Ok(from), Ok(to)) = (usize::try_from(i), usize::try_from(i + by)) else { return };
        self.hl_edit(true, |rules, at| {
            if from < rules.len() && to < rules.len() {
                rules.swap(from, to);
                // The rule being edited stays the one being edited.
                *at = at.map(|a| match a {
                    a if a == from => to,
                    a if a == to => from,
                    a => a,
                });
            }
        });
    }
    pub fn highlight_rule_turn(&self, i: i32, on: bool) {
        let Ok(i) = usize::try_from(i) else { return };
        self.hl_edit(true, |rules, _| {
            if let Some(r) = rules.get_mut(i) {
                r.enabled = on;
            }
        });
    }
    /// Something in the rule's fields changed. What can't be used (half a colour) is said, and the rule keeps
    /// what it had there.
    pub fn highlight_form(&self) {
        let a = self.hl();
        let f = a.get_form();
        let colour =
            |t: &str| if t.trim().is_empty() { Some(None) } else { Colour::parse(t.trim()).map(Some) };
        let (fg, bg) = (colour(&f.fg), colour(&f.bg));
        let group = if f.group.trim().is_empty() { Some(0) } else { f.group.trim().parse::<u8>().ok() };
        let bad_colour = fg.is_none() || bg.is_none();
        a.set_colour_problem(if bad_colour { self.hl_say("bad-colour", "") } else { String::new() }.into());
        let at = self.state.borrow().highlight.rule;
        let Some(i) = at else { return };
        let cut = |t: &str, most: usize| t.chars().take(most).collect::<String>();
        let literal = f.mode == 1;
        // Too long, it isn't cut to another pattern: the rule keeps the one it had.
        let too_long = f.pattern.chars().count() > MAX_PATTERN;
        self.hl_edit(false, |rules, _| {
            let Some(r) = rules.get_mut(i) else { return };
            r.name = cut(&f.name, profiles::MAX_NAME);
            r.description = cut(&f.description, profiles::MAX_DESCRIPTION);
            if !too_long {
                r.pattern = f.pattern.to_string();
            }
            r.mode = if literal { Mode::Literal } else { Mode::Regex };
            r.whole_word = f.whole;
            r.case_sensitive = f.case;
            r.group = if literal { 0 } else { group.unwrap_or(r.group) };
            r.color = fg.unwrap_or(r.color);
            r.background = bg.unwrap_or(r.background);
            (r.bold, r.italic, r.underline) = (f.bold, f.italic, f.underline);
            r.keep_program_colours = f.keep;
        });
        let r = self.state.borrow().highlight.shown.as_ref().and_then(|p| p.rules.get(i).cloned());
        let problem = if too_long {
            self.hl_say("too-long", &MAX_PATTERN.to_string())
        } else if group.is_none() && !literal {
            self.hl_say("bad-group", "")
        } else {
            r.map(|r| self.hl_problem(&r)).unwrap_or_default()
        };
        a.set_problem(problem.into());
    }

    // ---- import and export ----

    pub fn highlight_import(&self) {
        if !self.highlight_keep() {
            return;
        }
        let n = {
            let mut st = self.state.borrow_mut();
            st.highlight.reading = st.highlight.reading.wrapping_add(1);
            st.highlight.reading
        };
        self.attempt(
            async move {
                use tokio::io::AsyncReadExt;
                let p = crate::outside::pick_kind("JSON", &["json"]).await.ok_or(Error::Cancelled)?;
                let mut bytes = Vec::new();
                tokio::fs::File::open(&p).await?.take(MOST_FILE).read_to_end(&mut bytes).await?;
                profiles::parse(&bytes)
            },
            move |ui, found| ui.highlight_read(n, found),
        );
    }
    /// A file was read: looked over, unless the page was left or another file picked meanwhile.
    pub fn highlight_read(&self, n: u32, found: Vec<Profile>) {
        if self.state.borrow().highlight.reading == n {
            self.highlight_look_over(found);
        }
    }
    /// What a file holds and what it would replace, before anything changes.
    pub fn highlight_look_over(&self, found: Vec<Profile>) {
        let entries = self.core.highlight_profiles();
        let plans = profiles::plan(found, &entries);
        let rows: Vec<HlImport> = plans
            .iter()
            .map(|p| {
                let other = p.conflict.as_ref().and_then(|(id, _)| find(&entries, id));
                let rules = self.hl_say("rules", &p.profile.rules.len().to_string());
                let detail = match p.profile.description.as_str() {
                    "" => rules,
                    d => format!("{rules}  ·  {d}"),
                };
                HlImport {
                    name: p.profile.name.as_str().into(),
                    detail: detail.into(),
                    conflict: other
                        .map(|e| self.hl_say("conflict", &self.hl_name(e)))
                        .unwrap_or_default()
                        .into(),
                    can_replace: can_replace(p),
                    // Nothing that is there is replaced unless that is picked.
                    how: i32::from(can_replace(p)),
                }
            })
            .collect();
        self.state.borrow_mut().highlight.incoming = plans;
        self.hl().set_imports(model(rows));
    }
    pub fn highlight_import_how(&self, i: i32, how: i32) {
        let rows = self.hl().get_imports();
        let Ok(i) = usize::try_from(i) else { return };
        if let Some(r) = rows.row_data(i) {
            rows.set_row_data(i, HlImport { how, ..r });
        }
    }
    pub fn highlight_import_done(&self, yes: bool) {
        let rows = self.hl().get_imports();
        let chosen: Vec<(Planned, Resolution)> = self
            .state
            .borrow()
            .highlight
            .incoming
            .iter()
            .cloned()
            .zip(rows.iter().map(|r| match (r.can_replace, r.how) {
                (true, 0) => Resolution::Replace,
                (true, 1) | (false, 0) => Resolution::KeepBoth,
                _ => Resolution::Skip,
            }))
            .collect();
        if yes {
            let entries = self.core.highlight_profiles();
            match profiles::import(&self.core.store, &self.core.settings, &entries, &chosen) {
                Ok((ids, change)) => {
                    if let Some(id) = ids.first() {
                        self.hl_show(id);
                        self.rehighlight();
                        self.hl_toast_undo(&self.hl_say("imported", &ids.len().to_string()), change);
                    }
                }
                // The file stays on the page, to choose otherwise.
                Err(e) => return self.toast_error(&e),
            }
        }
        self.state.borrow_mut().highlight.incoming.clear();
        self.hl().set_imports(model(Vec::new()));
    }
    pub fn highlight_export(&self) {
        if !self.highlight_keep() {
            return;
        }
        let Some(p) = self.state.borrow().highlight.shown.clone() else { return };
        let text = match profiles::export(&self.core.settings, &[exported(&p)]) {
            Ok(t) => t,
            Err(e) => return self.toast_error(&e),
        };
        let safe: String = p.name.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
        let name = format!("{}.highlighting.json", safe.trim_matches('-').to_lowercase());
        self.attempt(
            async move {
                let to = crate::outside::pick_save(&name).await.ok_or(Error::Cancelled)?;
                tokio::fs::write(&to, text).await?;
                Ok(to)
            },
            |ui, p| ui.toast(&ui.say("exported", &p.to_string_lossy(), ""), 0),
        );
    }
}

/// A profile as it goes in a file: the organisation's without the mark its id has here, which no file may have.
fn exported(p: &Profile) -> Profile {
    let id = p.id.strip_prefix(profiles::MANAGED_PREFIX).unwrap_or(&p.id).to_string();
    Profile { id, ..p.clone() }
}

/// Whether what a profile from a file conflicts with may be replaced: not the organisation's, nor None.
fn can_replace(p: &Planned) -> bool {
    p.conflict.as_ref().is_some_and(|(id, o)| *o != Origin::Managed && id != "none")
}

fn tone(c: shellglow_core::terminal::theme::Rgb) -> slint::Color {
    slint::Color::from_rgb_u8(c.0, c.1, c.2)
}
fn drawn(c: Colour, theme: &TermTheme) -> slint::Color {
    match c {
        Colour::Palette(n) => tone(theme.color(usize::from(n))),
        Colour::Rgb(r, g, b) => slint::Color::from_rgb_u8(r, g, b),
    }
}
