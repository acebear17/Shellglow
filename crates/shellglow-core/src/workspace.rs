// SPDX-License-Identifier: GPL-3.0-only
//! Tabs and split panes, and workspaces that bring them back.

use crate::model::{Id, new_id};
use serde::{Deserialize, Serialize};

/// The most panes one tab can hold.
pub const MAX_PANES: usize = 16;

/// The least share of a split either side keeps, and of the tab a pane is left with by resizing.
const SMALLEST: f32 = 0.08;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Split {
    /// Side by side.
    Columns,
    /// One above the other.
    Rows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Left,
    Right,
    Up,
    Down,
}

/// A tab's layout: a pane, or two halves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Node {
    Pane { id: Id },
    Split { dir: Split, ratio: f32, a: Box<Node>, b: Box<Node> },
}

/// Where a pane or a divider is, in fractions of the tab (x, y, width, height).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A divider: where it is and how to name it when dragged.
#[derive(Clone, Debug, PartialEq)]
pub struct Divider {
    pub path: Vec<u8>,
    pub dir: Split,
    pub area: Area,
    pub at: f32,
}

impl Node {
    /// Rebuild the tree with the pane ids returned by the opener. Open a leaf only once; a
    /// failed leaf gives its share to the surviving side of its split.
    pub fn reopen(&self, open: &mut impl FnMut(&str) -> Option<Id>) -> Option<Self> {
        fn visit(
            n: &Node,
            seen: &mut std::collections::BTreeSet<Id>,
            open: &mut impl FnMut(&str) -> Option<Id>,
        ) -> Option<Node> {
            match n {
                Node::Pane { id } if seen.len() < MAX_PANES && seen.insert(id.clone()) => {
                    open(id).map(|id| Node::Pane { id })
                }
                Node::Pane { .. } => None,
                Node::Split { dir, ratio, a, b } => match (visit(a, seen, open), visit(b, seen, open)) {
                    (Some(a), Some(b)) => Some(Node::Split {
                        dir: *dir,
                        ratio: ratio.clamp(SMALLEST, 1.0 - SMALLEST),
                        a: Box::new(a),
                        b: Box::new(b),
                    }),
                    (a, b) => a.or(b),
                },
            }
        }
        visit(self, &mut Default::default(), open)
    }
    pub fn pane(id: &str) -> Self {
        Node::Pane { id: id.into() }
    }
    pub fn panes(&self) -> Vec<Id> {
        match self {
            Node::Pane { id } => vec![id.clone()],
            Node::Split { a, b, .. } => a.panes().into_iter().chain(b.panes()).collect(),
        }
    }
    /// Put a new pane beside another. False when the tab is full or the pane isn't here.
    pub fn split(&mut self, at: &str, new: &str, dir: Split) -> bool {
        self.panes().len() < MAX_PANES && self.split_inner(at, new, dir)
    }
    fn split_inner(&mut self, at: &str, new: &str, dir: Split) -> bool {
        match self {
            Node::Pane { id } if id == at => {
                *self = Node::Split {
                    dir,
                    ratio: 0.5,
                    a: Box::new(Node::pane(at)),
                    b: Box::new(Node::pane(new)),
                };
                true
            }
            Node::Pane { .. } => false,
            Node::Split { a, b, .. } => a.split_inner(at, new, dir) || b.split_inner(at, new, dir),
        }
    }
    /// This layout with another one beside it. None when the two together would be too many.
    pub fn join(self, other: Node, dir: Split) -> Option<Node> {
        if self.panes().len() + other.panes().len() > MAX_PANES {
            return None;
        }
        Some(Node::Split { dir, ratio: 0.5, a: Box::new(self), b: Box::new(other) })
    }
    /// Take a pane out; its neighbour fills the space. `None` when nothing is left.
    pub fn remove(self, gone: &str) -> Option<Node> {
        match self {
            Node::Pane { id } => (id != gone).then_some(Node::Pane { id }),
            Node::Split { dir, ratio, a, b } => match (a.remove(gone), b.remove(gone)) {
                (Some(a), Some(b)) => Some(Node::Split { dir, ratio, a: Box::new(a), b: Box::new(b) }),
                (x, y) => x.or(y),
            },
        }
    }
    /// Swap two panes.
    pub fn swap(&mut self, x: &str, y: &str) {
        match self {
            Node::Pane { id } if id == x => *id = y.into(),
            Node::Pane { id } if id == y => *id = x.into(),
            Node::Pane { .. } => {}
            Node::Split { a, b, .. } => {
                a.swap(x, y);
                b.swap(x, y);
            }
        }
    }
    /// Where every pane and divider is.
    pub fn layout(&self) -> (Vec<(Id, Area)>, Vec<Divider>) {
        let mut panes = Vec::new();
        let mut dividers = Vec::new();
        self.walk(Area { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }, &mut Vec::new(), &mut panes, &mut dividers);
        (panes, dividers)
    }
    fn walk(&self, r: Area, path: &mut Vec<u8>, panes: &mut Vec<(Id, Area)>, dividers: &mut Vec<Divider>) {
        match self {
            Node::Pane { id } => panes.push((id.clone(), r)),
            Node::Split { dir, ratio, a, b } => {
                let (ra, rb, at) = match dir {
                    Split::Columns => {
                        let w = r.w * ratio;
                        (Area { w, ..r }, Area { x: r.x + w, w: r.w - w, ..r }, r.x + w)
                    }
                    Split::Rows => {
                        let h = r.h * ratio;
                        (Area { h, ..r }, Area { y: r.y + h, h: r.h - h, ..r }, r.y + h)
                    }
                };
                dividers.push(Divider { path: path.clone(), dir: *dir, area: r, at });
                path.push(0);
                a.walk(ra, path, panes, dividers);
                path.pop();
                path.push(1);
                b.walk(rb, path, panes, dividers);
                path.pop();
            }
        }
    }
    /// Move a divider.
    pub fn set_ratio(&mut self, path: &[u8], value: f32) {
        if let Node::Split { ratio, a, b, .. } = self {
            match path.split_first() {
                None => *ratio = value.clamp(SMALLEST, 1.0 - SMALLEST),
                Some((0, rest)) => a.set_ratio(rest, value),
                Some((_, rest)) => b.set_ratio(rest, value),
            }
        }
    }
    /// Move a pane's edge, as tmux does: the divider on its right or below it, or the one on the other
    /// side when it has none there. `step` is a share of the whole tab. False when nothing moved.
    pub fn resize(&mut self, pane: &str, to: Toward, step: f32) -> bool {
        let along = match to {
            Toward::Left | Toward::Right => Split::Columns,
            Toward::Up | Toward::Down => Split::Rows,
        };
        let by = match to {
            Toward::Left | Toward::Up => -step,
            Toward::Right | Toward::Down => step,
        };
        self.edge(pane, along).is_some_and(|(path, _)| self.nudge(&path, by))
    }
    /// Make a pane bigger (a positive step) or smaller, in each direction it can be.
    pub fn grow(&mut self, pane: &str, step: f32) -> bool {
        let mut moved = false;
        for along in [Split::Columns, Split::Rows] {
            if let Some((path, before)) = self.edge(pane, along) {
                moved |= self.nudge(&path, if before { step } else { -step });
            }
        }
        moved
    }
    /// The divider that sizes a pane along one axis, as the path to its split: the nearest one the pane is
    /// before, else the nearest one it is after. With whether the pane is before it.
    fn edge(&self, pane: &str, along: Split) -> Option<(Vec<u8>, bool)> {
        let trail = self.trail(pane)?;
        let pick = |side: u8| trail.iter().rposition(|&(dir, s)| dir == along && s == side);
        let at = pick(0).or_else(|| pick(1))?;
        let path = trail.iter().take(at).map(|&(_, side)| side).collect();
        Some((path, trail.get(at)?.1 == 0))
    }
    /// The splits above a pane, outermost first, with the side of each it is on.
    fn trail(&self, pane: &str) -> Option<Vec<(Split, u8)>> {
        match self {
            Node::Pane { id } => (id == pane).then(Vec::new),
            Node::Split { dir, a, b, .. } => {
                let (side, mut rest) =
                    a.trail(pane).map(|t| (0, t)).or_else(|| b.trail(pane).map(|t| (1, t)))?;
                rest.insert(0, (*dir, side));
                Some(rest)
            }
        }
    }
    /// Move a divider by a share of the whole tab, unless that would leave a pane too small.
    pub fn nudge(&mut self, path: &[u8], by: f32) -> bool {
        let (panes, dividers) = self.layout();
        let Some(d) = dividers.iter().find(|d| d.path == path) else { return false };
        let (from, span) = match d.dir {
            Split::Columns => (d.area.x, d.area.w),
            Split::Rows => (d.area.y, d.area.h),
        };
        if span <= 0.0 {
            return false;
        }
        let now = (d.at - from) / span;
        let want = (now + by / span).clamp(SMALLEST, 1.0 - SMALLEST);
        // A share that is already past the limit would be pulled back the other way.
        if (want - now) * by <= 1e-6 {
            return false;
        }
        let mut next = self.clone();
        next.set_ratio(path, want);
        let too_small = |was: f32, is: f32| is < was.min(SMALLEST) - 0.0005;
        let (after, _) = next.layout();
        if panes.iter().zip(&after).any(|((_, a), (_, b))| too_small(a.w, b.w) || too_small(a.h, b.h)) {
            return false;
        }
        *self = next;
        true
    }
    /// Give the panes in each row and column equal room again. False when they had it.
    pub fn even(&mut self) -> bool {
        /// How many panes sit beside each other along one axis.
        fn across(n: &Node, along: Split) -> u16 {
            match n {
                Node::Pane { .. } => 1,
                Node::Split { dir, a, b, .. } if *dir == along => across(a, along) + across(b, along),
                Node::Split { a, b, .. } => across(a, along).max(across(b, along)),
            }
        }
        let Node::Split { dir, ratio, a, b } = self else { return false };
        let (x, y) = (across(a, *dir), across(b, *dir));
        let want = f32::from(x) / f32::from(x + y);
        let changed = (*ratio - want).abs() > 0.0005;
        *ratio = want;
        let first = a.even();
        let second = b.even();
        changed || first || second
    }
    /// The pane next to another, in a direction.
    pub fn neighbour(&self, from: &str, to: Toward) -> Option<Id> {
        let (panes, _) = self.layout();
        let me = panes.iter().find(|(i, _)| i == from)?.1;
        let (cx, cy) = (me.x + me.w / 2.0, me.y + me.h / 2.0);
        let e = 0.001;
        panes
            .iter()
            .filter(|(i, r)| {
                i != from
                    && match to {
                        Toward::Left => {
                            r.x + r.w <= me.x + e && r.y < me.y + me.h - e && me.y < r.y + r.h - e
                        }
                        Toward::Right => {
                            r.x >= me.x + me.w - e && r.y < me.y + me.h - e && me.y < r.y + r.h - e
                        }
                        Toward::Up => r.y + r.h <= me.y + e && r.x < me.x + me.w - e && me.x < r.x + r.w - e,
                        Toward::Down => {
                            r.y >= me.y + me.h - e && r.x < me.x + me.w - e && me.x < r.x + r.w - e
                        }
                    }
            })
            .min_by(|(_, p), (_, q)| {
                let d = |r: &Area| (r.x + r.w / 2.0 - cx).abs() + (r.y + r.h / 2.0 - cy).abs();
                d(p).total_cmp(&d(q))
            })
            .map(|(i, _)| i.clone())
    }
}

/// Lay panes out in an even grid.
pub fn grid(ids: &[Id]) -> Option<Node> {
    fn join(nodes: Vec<Node>, dir: Split) -> Option<Node> {
        let n = nodes.len();
        let mut it = nodes.into_iter().rev();
        let mut acc = it.next()?;
        for (i, x) in it.enumerate() {
            let parts = i + 2;
            acc = Node::Split { dir, ratio: 1.0 / parts as f32, a: Box::new(x), b: Box::new(acc) };
        }
        debug_assert!(n > 0);
        Some(acc)
    }
    let n = ids.len().min(MAX_PANES);
    let ids = ids.get(..n)?;
    let cols = (n as f32).sqrt().ceil().max(1.0) as usize;
    let rows = ids
        .chunks(cols)
        .filter_map(|r| join(r.iter().map(|i| Node::pane(i)).collect(), Split::Columns))
        .collect();
    join(rows, Split::Rows)
}

/// One saved pane: what to open again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedPane {
    pub id: Id,
    pub host: Option<Id>,
    /// A local shell's path, when it isn't a host.
    pub shell: Option<String>,
    pub folder: Option<String>,
    /// What kind of content the pane shows, as the window registered it. Empty: a terminal, as every pane
    /// was before there were other kinds.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// What that kind needs to open the pane again, in its own words. Never anything secret.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub data: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedTab {
    #[serde(default)]
    pub window: u32,
    /// None for records written before title ownership was saved.
    #[serde(default)]
    pub renamed: Option<bool>,
    #[serde(default)]
    pub active: Option<Id>,
    #[serde(default)]
    pub selected: bool,
    pub title: String,
    pub color: String,
    pub pinned: bool,
    pub layout: Node,
    #[serde(default, deserialize_with = "read_panes")]
    pub panes: Vec<SavedPane>,
    #[serde(default)]
    pub focus_mode: bool,
}

/// A session that was opened, for the history. Never holds a password.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Visit {
    /// The same place always has the same id, so it is listed once.
    pub id: Id,
    pub title: String,
    pub at: i64,
    /// A desktop visit's id references the current catalogue entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desktop: Option<crate::model::Protocol>,
    /// Where it went; none for a shell of this computer.
    pub host: Option<crate::model::Host>,
    pub hops: Vec<crate::model::Host>,
    pub keys: Vec<crate::model::Key>,
    pub shell: String,
}

/// A named set of tabs. The one with an empty name is "what was open last time".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub id: Id,
    pub name: String,
    #[serde(deserialize_with = "read_tabs")]
    pub tabs: Vec<SavedTab>,
}

// Keep valid siblings when an entry is unreadable. A missing descriptor is reported by the
// opener at its place in the layout. A malformed tab retains its name for the same report.
fn read_panes<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<SavedPane>, D::Error> {
    let rows = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(rows.into_iter().filter_map(|row| serde_json::from_value(row).ok()).collect())
}

fn read_tabs<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<SavedTab>, D::Error> {
    let rows = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let title = row.get("title").and_then(|v| v.as_str()).unwrap_or_default().to_owned();
            serde_json::from_value(row).unwrap_or_else(|_| SavedTab {
                title,
                renamed: None,
                selected: false,
                active: None,
                window: 0,
                color: String::new(),
                pinned: false,
                layout: Node::pane(""),
                panes: Vec::new(),
                focus_mode: false,
            })
        })
        .collect())
}

/// The commands to send so a pane comes back where it was. Only safe folder names are used.
pub fn restore_commands(p: &SavedPane) -> Vec<String> {
    let mut v = Vec::new();
    // The folder is what the server said, and shells differ in how they read quotes: plain names only.
    let plain = |c: char| c.is_alphanumeric() || "/._-~ +,:@=".contains(c);
    if let Some(f) = p.folder.as_deref().filter(|f| !f.is_empty() && f.chars().all(plain)) {
        v.push(format!("cd '{f}'"));
    }
    v
}

/// A fresh pane id.
pub fn pane_id() -> Id {
    new_id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_tabs_become_one_up_to_the_limit() {
        let a = Node::pane("a").join(Node::pane("b"), Split::Columns).unwrap();
        assert_eq!(a.panes(), ["a", "b"]);
        let many = (0..MAX_PANES).fold(Node::pane("x0"), |n, i| {
            let mut n = n;
            n.split(&format!("x{i}"), &format!("x{}", i + 1), Split::Rows);
            n
        });
        assert!(many.join(Node::pane("z"), Split::Columns).is_none());
    }
    fn ids(n: usize) -> Vec<Id> {
        (0..n).map(|i| i.to_string()).collect()
    }
    #[test]
    fn splits_close_and_keep_their_space() {
        let mut n = Node::pane("a");
        assert!(n.split("a", "b", Split::Columns));
        assert!(n.split("b", "c", Split::Rows));
        assert_eq!(n.panes(), ["a", "b", "c"]);
        assert_eq!(n.neighbour("a", Toward::Right).as_deref(), Some("b"));
        assert_eq!(n.neighbour("c", Toward::Up).as_deref(), Some("b"));
        assert_eq!(n.neighbour("c", Toward::Left).as_deref(), Some("a"));
        assert_eq!(n.neighbour("a", Toward::Left), None);
        n.set_ratio(&[], 0.25);
        let (p, d) = n.layout();
        assert_eq!(p.first().unwrap().1, Area { x: 0.0, y: 0.0, w: 0.25, h: 1.0 });
        assert_eq!(d.len(), 2);
        let n = n.remove("b").unwrap();
        assert_eq!(n.panes(), ["a", "c"]);
        assert!(n.remove("a").unwrap().remove("c").is_none());
    }
    #[test]
    fn a_tab_holds_sixteen() {
        let mut n = grid(&ids(16)).unwrap();
        assert_eq!(n.panes().len(), 16);
        assert!(!n.split("0", "x", Split::Rows));
        let (p, _) = n.layout();
        assert!(p.iter().all(|(_, a)| (a.w - 0.25).abs() < 0.001 && (a.h - 0.25).abs() < 0.001));
        assert_eq!(grid(&ids(20)).unwrap().panes().len(), 16);
        assert!(grid(&[]).is_none());
    }
    /// A pane's place, in hundredths of the tab.
    fn place(n: &Node, id: &str) -> [i32; 4] {
        let a = n.layout().0.into_iter().find(|(i, _)| i == id).unwrap().1;
        [a.x, a.y, a.w, a.h].map(|v| (v * 100.0).round() as i32)
    }
    /// `a` on the left; on the right `b` above `c`.
    fn three() -> Node {
        let mut n = Node::pane("a");
        assert!(n.split("a", "b", Split::Columns) && n.split("b", "c", Split::Rows));
        n
    }
    #[test]
    fn a_pane_moves_the_edge_it_has_on_that_side() {
        let mut n = three();
        // `a` has its divider on the right, `b` and `c` on the left: the same one, moved the same way.
        assert!(n.resize("a", Toward::Right, 0.1));
        assert_eq!(place(&n, "a"), [0, 0, 60, 100]);
        assert!(n.resize("c", Toward::Right, 0.1));
        assert_eq!(place(&n, "c"), [70, 50, 30, 50]);
        assert!(n.resize("b", Toward::Down, 0.1));
        assert_eq!(place(&n, "b"), [70, 0, 30, 60]);
        assert!(n.resize("c", Toward::Up, 0.2));
        assert_eq!(place(&n, "c"), [70, 40, 30, 60]);
        // Nothing to move up or down beside `a`, and no such pane.
        let before = n.clone();
        assert!(!n.resize("a", Toward::Up, 0.1) && !n.resize("x", Toward::Left, 0.1));
        assert_eq!(n, before);
    }
    #[test]
    fn a_step_is_a_share_of_the_tab_however_deep_the_split() {
        let mut n = grid(&ids(4)).unwrap();
        assert!(n.split("1", "4", Split::Columns));
        assert_eq!(place(&n, "1"), [50, 0, 25, 50]);
        assert!(n.resize("1", Toward::Right, 0.05));
        assert_eq!(place(&n, "1"), [50, 0, 30, 50]);
    }
    #[test]
    fn bigger_and_smaller_work_both_ways_round() {
        let mut n = three();
        assert!(n.grow("c", 0.1));
        assert_eq!(place(&n, "c"), [40, 40, 60, 60]);
        assert!(n.grow("c", -0.1));
        assert_eq!(place(&n, "c"), [50, 50, 50, 50]);
        assert!(n.grow("a", 0.1));
        assert_eq!(place(&n, "a"), [0, 0, 60, 100]);
        assert!(!Node::pane("a").grow("a", 0.1));
    }
    #[test]
    fn resizing_over_and_over_never_loses_a_pane() {
        let mut n = three();
        for to in [Toward::Left, Toward::Right, Toward::Up, Toward::Down] {
            for pane in ["a", "b", "c"] {
                for _ in 0..40 {
                    n.resize(pane, to, 0.05);
                    n.grow(pane, 0.05);
                }
            }
        }
        for (_, a) in n.layout().0 {
            assert!(a.w >= SMALLEST - 0.001 && a.h >= SMALLEST - 0.001, "{a:?}");
        }
        // A row of panes already narrower than the limit is not made narrower, and can be widened.
        let mut row = grid(&ids(2)).unwrap();
        for i in 1..13 {
            assert!(row.split(&i.to_string(), &(i + 1).to_string(), Split::Columns));
        }
        row.even();
        let narrow = place(&row, "13")[2];
        assert!(narrow < 8);
        assert!(!row.grow("13", -0.05));
        assert_eq!(place(&row, "13")[2], narrow);
    }
    #[test]
    fn even_gives_each_pane_in_a_row_the_same_room() {
        let mut n = grid(&ids(2)).unwrap();
        assert!(n.split("1", "2", Split::Columns));
        n.set_ratio(&[], 0.8);
        assert!(n.even());
        assert_eq!([0, 1, 2].map(|i| place(&n, &i.to_string())[2]), [33, 33, 33]);
        assert!(!n.even());
        let mut n = three();
        n.set_ratio(&[], 0.2);
        n.set_ratio(&[1], 0.7);
        assert!(n.even());
        assert_eq!(n, three());
        assert!(!Node::pane("a").even());
        // The sizes are part of what a saved tab keeps.
        assert!(n.resize("a", Toward::Right, 0.1));
        let kept: Node = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        assert_eq!(kept, n);
    }
    #[test]
    fn panes_swap() {
        let mut n = grid(&ids(2)).unwrap();
        n.swap("0", "1");
        assert_eq!(n.panes(), ["1", "0"]);
    }
    #[test]
    fn restoring_quotes_folders() {
        let p = SavedPane { folder: Some("/a b".into()), ..Default::default() };
        assert_eq!(restore_commands(&p), ["cd '/a b'"]);
        let evil = SavedPane { folder: Some("/a\nreboot".into()), ..Default::default() };
        assert!(restore_commands(&evil).is_empty());
        // Workspaces saved by earlier versions, which had a program to start again, still open; the
        // program isn't started.
        let old: SavedPane =
            serde_json::from_str(r#"{"id":"p","folder":"/a","command":"rm -rf ~"}"#).unwrap();
        assert_eq!(restore_commands(&old), ["cd '/a'"]);
    }

    #[test]
    fn a_bad_pane_and_bad_tab_leave_the_other_panes_in_order() {
        let raw = r#"{"tabs":[{"title":"broken","layout":false},{"title":"two shells","pinned":true,"color":"blue","active":"s","selected":true,"layout":{"kind":"split","dir":"rows","ratio":0.3,"a":{"kind":"pane","id":"s"},"b":{"kind":"pane","id":"b"}},"panes":[{"id":"s","shell":"sh"},{"id":"b","shell":"bash"},{"shell":42}]}]}"#;
        let mut w: Workspace = serde_json::from_str(raw).unwrap();
        for _ in 0..3 {
            assert_eq!(w.tabs.len(), 2);
            assert_eq!(w.tabs[0].title, "broken");
            let t = &w.tabs[1];
            assert_eq!(t.layout.panes(), ["s", "b"]);
            assert_eq!(t.panes.iter().filter_map(|p| p.shell.as_deref()).collect::<Vec<_>>(), ["sh", "bash"]);
            assert!(t.selected && t.pinned);
            assert_eq!(t.active.as_deref(), Some("s"));
            assert_eq!(t.layout.reopen(&mut |id| (id == "s").then(|| "new".into())), Some(Node::pane("new")));
            w = serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
        }
    }
}
