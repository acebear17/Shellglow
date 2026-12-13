// SPDX-License-Identifier: GPL-3.0-only
//! One memory limit for the scrollback of all terminals (ADR 0059): near it, old lines are compacted; only when
//! that isn't enough are the oldest let go.

use crate::live::Live;
use crate::terminal::FRESH;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

/// The setting for the limit, in MB.
pub const SETTING: &str = "terminal.scrollback_memory_mb";
/// Lines that stay as they are even when everything else is compacted: more than any window shows, so that one
/// made taller still finds its lines.
const LEAST: usize = 500;
/// How long to leave it when nothing could be done.
const REST: Duration = Duration::from_millis(250);

/// The limit the settings give, in bytes.
pub(crate) fn limit(settings: &crate::settings::Settings) -> usize {
    usize::try_from(settings.int(SETTING)).unwrap_or(1024).saturating_mul(1 << 20)
}

/// How much memory the scrollback of every terminal takes, and how much it may.
pub struct Scrollback {
    used: AtomicUsize,
    limit: AtomicUsize,
    /// The last try could not get under the limit: waiting for it helps nobody.
    stuck: AtomicBool,
    wake: tokio::sync::Notify,
}

impl Scrollback {
    #[must_use]
    pub fn new(limit: usize) -> Self {
        Self {
            used: AtomicUsize::new(0),
            limit: AtomicUsize::new(limit),
            stuck: AtomicBool::new(false),
            wake: tokio::sync::Notify::new(),
        }
    }
    /// What all terminals take now, in bytes, about.
    pub fn used(&self) -> usize {
        self.used.load(Ordering::Relaxed)
    }
    pub fn limit(&self) -> usize {
        self.limit.load(Ordering::Relaxed)
    }
    /// Compacting starts here: 95% of the limit.
    fn start(&self) -> usize {
        self.limit() / 100 * 95
    }
    /// And goes on until here, so it doesn't start again at every line: 85%.
    fn enough(&self) -> usize {
        self.limit() / 100 * 85
    }
    pub fn set_limit(&self, bytes: usize) {
        self.limit.store(bytes, Ordering::Relaxed);
        self.stuck.store(false, Ordering::Relaxed);
        if self.used() > self.start() {
            self.wake.notify_one();
        }
    }
    /// A terminal that took `before` takes `now`.
    pub(crate) fn changed(&self, before: usize, now: usize) {
        if now > before {
            self.used.fetch_add(now - before, Ordering::Relaxed);
            if self.used() > self.start() {
                self.wake.notify_one();
            }
        } else {
            self.used.fetch_sub(before - now, Ordering::Relaxed);
        }
    }
    /// Output should wait a moment: the limit is passed, and room is being made.
    pub(crate) fn full(&self) -> bool {
        self.used() > self.limit() && !self.stuck.load(Ordering::Relaxed)
    }

    /// Make room in these terminals, a short step at a time. False when it still isn't enough.
    pub fn make_room(&self, all: &[Arc<Live>]) -> bool {
        let mut order: Vec<_> = all.iter().map(|l| (l.shown(), l)).collect();
        // Those on no screen first, the one shown longest ago before the others.
        order.sort_by_key(|(shown, _)| *shown);
        let each = |target: usize, step: &dyn Fn(&Live) -> bool| {
            for (_, l) in &order {
                while self.used() > target {
                    if !step(l) {
                        break;
                    }
                }
            }
        };
        if self.used() > self.start() {
            each(self.enough(), &|l| l.compact(FRESH));
            // Newer lines too, before any line is lost.
            each(self.start(), &|l| l.compact(LEAST));
            each(self.limit(), &Live::let_oldest_go);
        }
        let done = self.used() <= self.limit();
        self.stuck.store(!done, Ordering::Relaxed);
        done
    }

    /// Make room whenever it is needed, for as long as there is an `owner` to say which terminals there are.
    pub(crate) async fn watch(self: Arc<Self>, sessions: impl Fn() -> Option<Vec<Arc<Live>>>) {
        loop {
            self.wake.notified().await;
            let Some(all) = sessions() else { return };
            let me = self.clone();
            let done = tokio::task::spawn_blocking(move || me.make_room(&all)).await;
            if !done.unwrap_or(false) {
                tokio::time::sleep(REST).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Protocol;
    use crate::terminal::TermOptions;

    fn live(id: &str, memory: &Arc<Scrollback>) -> Arc<Live> {
        let l =
            Live::new(id, id, None, Protocol::Ssh, (160, 40), TermOptions::default(), Arc::new(|_, _| ()));
        l.count_in(memory);
        l
    }
    fn fill(l: &Live, lines: usize) {
        let mut s = String::new();
        for i in 0..lines {
            s += &format!("{i:06} \x1b[32mok\x1b[0m a line of about sixty-five characters, as most are\r\n");
            if s.len() > 16_000 || i + 1 == lines {
                l.feed(s.as_bytes());
                s.clear();
            }
        }
    }
    const MB: usize = 1 << 20;

    #[test]
    fn below_the_limit_nothing_is_compacted() {
        let m = Arc::new(Scrollback::new(100 * MB));
        let a = live("a", &m);
        fill(&a, 20_000);
        let used = m.used();
        assert!(used > 70 * MB && used < 95 * MB, "{used}");
        assert!(m.make_room(std::slice::from_ref(&a)));
        assert_eq!(m.used(), used);
    }

    #[test]
    fn near_it_the_terminal_shown_longest_ago_is_compacted_first() {
        let m = Arc::new(Scrollback::new(150 * MB));
        let all = ["a", "b", "c"].map(|id| live(id, &m));
        for l in &all {
            fill(l, 12_000);
        }
        let [a, b, c] = &all;
        b.on_screen(true);
        a.on_screen(true);
        a.on_screen(false);
        // `c` was never shown, `a` was, `b` is on the screen.
        let before = all.each_ref().map(|l| l.with(|t| (t.weight(), t.history())));
        assert!(m.make_room(&all));
        assert!(m.used() <= m.enough());
        let after = all.each_ref().map(|l| l.with(|t| (t.weight(), t.history())));
        assert!(after[2].0 < before[2].0, "c is compacted");
        assert_eq!(after[1], before[1], "b is left alone");
        assert_eq!(before.map(|x| x.1), after.map(|x| x.1), "no line is lost");
        assert!(c.with(|t| !t.shows_cut()));
    }

    #[test]
    fn ten_full_terminals_stay_under_the_limit_with_every_line() {
        let m = Arc::new(Scrollback::new(1024 * MB));
        let all: Vec<_> = (0..10).map(|i| live(&i.to_string(), &m)).collect();
        // A tenth of the lines, and of the limit, where every step is slow.
        let (lines, limit) = if cfg!(debug_assertions) { (10_000, 300 * MB) } else { (100_000, 1024 * MB) };
        m.set_limit(limit);
        for l in &all {
            fill(l, lines);
            assert!(m.make_room(&all));
            assert!(m.used() <= limit, "{}", m.used());
        }
        for l in &all {
            l.with(|t| {
                assert!(t.history() >= lines - 40, "{}", t.history());
                t.scroll_to_top();
                assert!(t.row_text(0).starts_with("000000 ok a line"), "{}", t.row_text(0));
                assert!(!t.shows_cut());
            });
        }
        drop(all);
        assert_eq!(m.used(), 0, "closed terminals no longer count");
    }

    #[test]
    fn only_when_all_is_compacted_do_the_oldest_lines_go() {
        let m = Arc::new(Scrollback::new(20 * MB));
        let all = ["a", "b"].map(|id| live(id, &m));
        all.iter().for_each(|l| fill(l, 100_000));
        let [a, b] = &all;
        b.on_screen(true);
        assert!(m.make_room(&all));
        assert!(m.used() <= 20 * MB);
        let cut = |l: &Live| {
            l.with(|t| {
                t.scroll_to_top();
                (t.history(), t.shows_cut())
            })
        };
        assert!(cut(a).1 && cut(a).0 < 99_000, "{:?}", cut(a));
        assert!(cut(b).0 >= cut(a).0);
        // With less than what must stay there is no more to do, and output doesn't wait for it.
        m.set_limit(MB);
        assert!(!m.make_room(&all));
        assert!(!m.full());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn room_is_made_as_output_arrives() {
        let m = Arc::new(Scrollback::new(60 * MB));
        let l = live("a", &m);
        let list = vec![l.clone()];
        tokio::spawn(m.clone().watch(move || Some(list.clone())));
        tokio::task::spawn_blocking(move || fill(&l, 60_000)).await.unwrap();
        for _ in 0..500 {
            if m.used() <= m.start() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{} MB are in use", m.used() / MB);
    }
}
