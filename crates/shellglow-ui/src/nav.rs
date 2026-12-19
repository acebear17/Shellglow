// SPDX-License-Identifier: GPL-3.0-only
//! The Settings screen's menu (ADR 0033 §1): its groups and pages, in order, in this one table. The menu is
//! drawn from it; nothing else decides the order. Inside each group, pages follow the main sidebar's order
//! where the sidebar has a page like them.

/// A page of Settings.
#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    /// What the code calls it: the schema's category for pages of settings, or the name of a page of its own.
    /// Never shown, never translated.
    pub id: &'static str,
    /// What the menu and the page's title say, in English; the window translates it.
    pub label: &'static str,
    /// The line under the page's title, in English; the window translates it.
    pub note: &'static str,
}

/// A group of pages, under a heading that is only words: it can't be focused or picked.
#[derive(Debug, PartialEq, Eq)]
pub struct Group {
    pub id: &'static str,
    pub label: &'static str,
    pub pages: &'static [Page],
}

/// The page of password managers, which has rows of its own.
pub const MANAGERS: &str = "Password managers";
/// About, which shows the program rather than rows.
pub const ABOUT: &str = "About";
/// Keyboard shortcuts, which lists actions rather than settings.
pub const SHORTCUTS: &str = "Keyboard shortcuts";
/// Highlighting, which has profiles and their rules (ADR 0054).
pub const HIGHLIGHTING: &str = "Highlighting";

/// The menu.
pub static MENU: &[Group] = &[
    Group {
        id: "general",
        label: "General",
        pages: &[
            Page {
                id: "Interface",
                label: "Interface",
                note: "Language, colours, text size, motion, and what closing the window does.",
            },
            Page {
                id: "Terminal",
                label: "Terminal",
                note: "Font, cursor, pasting, links and words. Snippets have no settings of their own. Keys are on Keyboard shortcuts.",
            },
            Page {
                id: SHORTCUTS,
                label: "Keyboard shortcuts",
                note: "Every key that starts an action, and the keys you gave them.",
            },
            Page {
                id: HIGHLIGHTING,
                label: "Highlighting",
                note: "The words terminals colour: profiles, their rules, and how they look.",
            },
            Page {
                id: "Documents",
                label: "Documents",
                note: "Files opened in a tab: where they open, wrapping, line numbers and indentation.",
            },
        ],
    },
    Group {
        id: "connections",
        label: "Connections",
        pages: &[
            Page {
                id: "Hosts",
                label: "Hosts",
                note: "The list of hosts: which ones answer, importing and exporting.",
            },
            Page {
                id: "SSH",
                label: "SSH",
                note: "How connections are made. SSH keys are kept in the vault, as the Keys page shows.",
            },
            Page {
                id: "Remote desktops",
                label: "Remote desktops",
                note: "RDP and VNC: where they open, what protects them, the clipboard and the picture.",
            },
            Page { id: "File transfer", label: "File transfer", note: "Copying files to and from hosts." },
            Page {
                id: "Port forwarding",
                label: "Port forwarding",
                note: "Who may reach forwarded ports, and starting saved forwards.",
            },
        ],
    },
    Group {
        id: "tools",
        label: "Tools",
        pages: &[
            Page { id: "Network tools", label: "Network tools", note: "Which network tools may be used." },
            Page {
                id: "Local servers",
                label: "Local servers",
                note: "Small servers this computer can run for others.",
            },
            Page {
                id: "Scripting",
                label: "Scripts",
                note: "Lua scripts: what they may reach, how long they may run, and what is kept of their runs.",
            },
        ],
    },
    Group {
        id: "data",
        label: "Data",
        pages: &[
            Page {
                id: "History",
                label: "History",
                note: "Whether the connections you open and the commands you type are remembered.",
            },
            Page {
                id: "Logs",
                label: "Session logs",
                note: "Saving what sessions show, and how long session logs are kept.",
            },
        ],
    },
    Group {
        id: "security",
        label: "Security",
        pages: &[
            Page {
                id: "Vault",
                label: "Vault",
                note: "Where passwords and the SSH keys of the Keys page are kept, and how it locks.",
            },
            Page { id: MANAGERS, label: "Password managers", note: "" },
            Page { id: "AI access", label: "AI access", note: "What AI programs may do through Shellglow." },
            Page {
                id: "Assist",
                label: "AI Assist",
                note: "Suggestions and remarks in the terminal from your own AI apps.",
            },
        ],
    },
    Group {
        id: "app",
        label: "App",
        pages: &[
            Page { id: "Updates", label: "Updates", note: "New versions of Shellglow." },
            Page { id: ABOUT, label: "About", note: "" },
        ],
    },
];

/// Every page, in the menu's order: what Settings' page numbers count.
pub fn pages() -> impl Iterator<Item = &'static Page> {
    MENU.iter().flat_map(|g| g.pages.iter())
}

/// A page by its id.
pub fn page(id: &str) -> Option<&'static Page> {
    pages().find(|p| p.id == id)
}

/// One line of the menu as drawn: a group's heading, or a page with its number.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    Heading(&'static Group),
    Page(usize, &'static Page),
}

/// The menu's lines, headings included, in order.
pub fn lines() -> Vec<Line> {
    let mut out = Vec::new();
    let mut at = 0;
    for g in MENU {
        out.push(Line::Heading(g));
        for p in g.pages {
            out.push(Line::Page(at, p));
            at += 1;
        }
    }
    out
}
