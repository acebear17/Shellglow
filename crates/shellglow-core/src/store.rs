// SPDX-License-Identifier: GPL-3.0-only
//! What a person saved, in one SQLite file. Secrets never come here: only references to them do.

use crate::model::{Forward, Group, Host, Id, Identity, Key, KnownHost, Macro, Snippet, new_id};
use crate::session::{Known, KnownHosts, host_name};
use crate::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// A kind of thing that can be saved.
pub trait Item: Serialize + DeserializeOwned + Clone + Send + 'static {
    const KIND: &'static str;
    fn id(&self) -> &str;
    fn set_id(&mut self, id: Id);
}

macro_rules! item {
    ($($t:ty => $k:literal),* $(,)?) => {$(
        impl Item for $t {
            const KIND: &'static str = $k;
            fn id(&self) -> &str { &self.id }
            fn set_id(&mut self, id: Id) { self.id = id; }
        }
    )*};
}
item! { Host => "host", Group => "group", Identity => "identity", Key => "key", Snippet => "snippet",
Forward => "forward", Macro => "macro", KnownHost => "known_host", crate::workspace::Workspace => "workspace", crate::workspace::Visit => "visit",
crate::terminal::highlight::profiles::Profile => "highlight_profile" }

/// One undoable step: how to put things back.
struct Undo {
    n: u64,
    label: String,
    rows: Vec<(String, String, Option<String>)>,
}

/// The saved data. Cheap to clone.
#[derive(Clone)]
pub struct Store {
    db: Arc<Mutex<Connection>>,
    undo: Arc<Mutex<Vec<Undo>>>,
    undos: Arc<std::sync::atomic::AtomicU64>,
    /// Bumped on every committed write to the `item` table through this handle.
    items_gen: Arc<std::sync::atomic::AtomicU64>,
}

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
CREATE TABLE IF NOT EXISTS item (kind TEXT NOT NULL, id TEXT NOT NULL, json TEXT NOT NULL, PRIMARY KEY (kind, id)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS setting (key TEXT PRIMARY KEY, json TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS history (id INTEGER PRIMARY KEY, host TEXT NOT NULL, command TEXT NOT NULL, at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS history_command ON history (command);
CREATE TABLE IF NOT EXISTS log (id TEXT PRIMARY KEY, host TEXT NOT NULL, label TEXT NOT NULL, started INTEGER NOT NULL,
  ended INTEGER NOT NULL, path TEXT NOT NULL, bookmarked INTEGER NOT NULL DEFAULT 0, comment TEXT NOT NULL DEFAULT '');
";
const VERSION: i32 = 1;

/// Make a folder that only the person can look into. One that is there already is made so too, when it is
/// theirs to change. Windows folders keep what they inherit from where they are.
pub(crate) fn make_private(folder: &Path) -> Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Open a new file only the person can read: made that way, never changed to it afterwards.
pub(crate) fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)
}

/// Write a whole file at once, readable by the person only: what was there stays until the new one is
/// complete, and a file cut short is never left behind.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temp = path.with_file_name(format!(".{name}.{}.part", new_id()));
    let written = create_private(&temp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    match written.and_then(|()| shellglow_osbind::rename_over(&temp, path)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&temp);
            Err(e.into())
        }
    }
}

/// Holds a file as a virus scanner does, others may read and write it but not take its name, for `ms`.
#[cfg(all(test, windows))]
pub(crate) fn held_for(path: &Path, ms: u64) -> std::thread::JoinHandle<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let held = std::fs::OpenOptions::new().read(true).share_mode(3).open(path);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        drop(held);
    })
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(p) = path.parent() {
            make_private(p)?;
        }
        // Made private before anything is in it; one from before is made private too.
        match create_private(path) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
        Self::setup(Connection::open(path)?)
    }
    pub fn memory() -> Result<Self> {
        Self::setup(Connection::open_in_memory()?)
    }
    fn setup(db: Connection) -> Result<Self> {
        let have: i32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if have > VERSION {
            return Err(Error::Store("this profile was made by a newer Shellglow".into()));
        }
        db.execute_batch(SCHEMA)?;
        db.pragma_update(None, "user_version", VERSION)?;
        Ok(Self {
            db: Arc::new(Mutex::new(db)),
            undo: Arc::default(),
            undos: Arc::default(),
            items_gen: Arc::default(),
        })
    }
    /// Monotonic revision of the `item` table: combines this handle's write counter with SQLite's
    /// `PRAGMA data_version` so writes from another connection also invalidate caches.
    pub fn items_revision(&self) -> (u64, i64) {
        let local = self.items_gen.load(std::sync::atomic::Ordering::Acquire);
        let ext =
            self.with(|db| Ok(db.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))?)).unwrap_or(0);
        (local, ext)
    }
    fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        // A step that failed halfway was rolled back by SQLite: the file is as it was before it.
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&db)
    }

    /// Preserve the startup snapshot before "last" starts tracking the new window.
    /// A failed copy must never offer an older "previous" workspace.
    pub fn prepare_restore(&self) -> Result<bool> {
        let Some(mut w) = self.get::<crate::workspace::Workspace>("last")?.filter(|w| !w.tabs.is_empty())
        else {
            return Ok(false);
        };
        w.id = "previous".into();
        self.put(&w)?;
        Ok(true)
    }

    pub fn all<T: Item>(&self) -> Result<Vec<T>> {
        self.with(|db| {
            let mut q = db.prepare_cached("SELECT json FROM item WHERE kind = ?1 ORDER BY id")?;
            let rows = q.query_map([T::KIND], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for r in rows {
                // One unreadable row must not hide the others.
                if let Ok(v) = serde_json::from_str(&r?) {
                    out.push(v);
                }
            }
            Ok(out)
        })
    }
    pub fn get<T: Item>(&self, id: &str) -> Result<Option<T>> {
        self.with(|db| {
            let j = read_row(db, T::KIND, id)?;
            Ok(j.map(|j| serde_json::from_str(&j)).transpose()?)
        })
    }
    /// Save; a thing without an id gets one. Returns the id.
    pub fn put<T: Item>(&self, item: &T) -> Result<Id> {
        self.put_all(std::slice::from_ref(item), "").map(|v| v.into_iter().next().unwrap_or_default())
    }
    /// Save several as one step that can be undone (when `label` is given).
    pub fn put_all<T: Item>(&self, items: &[T], label: &str) -> Result<Vec<Id>> {
        self.batch(label, |b| b.put_all(items))
    }
    /// Change one saved thing, as one step that can be undone (when `label` is given). What was removed
    /// meanwhile isn't made again ([`Error::NotFound`]), and what can't be read isn't written over.
    pub fn edit<T: Item>(&self, id: &str, label: &str, change: impl FnOnce(&mut T)) -> Result<()> {
        self.try_edit(id, label, |item: &mut T| {
            change(item);
            Ok(())
        })
        .map(drop)
    }
    /// [`Store::edit`] for a change that looks at what is saved now first and may refuse it: then nothing is
    /// written and its error is returned. Work that took time (signing in, reaching a server) changes only what
    /// it found out, on what is saved when it is done, never on a copy read before: what was saved meanwhile
    /// stays. Returns the number to give [`Store::undo`], `None` when nothing changed.
    pub fn try_edit<T: Item>(
        &self,
        id: &str,
        label: &str,
        change: impl FnOnce(&mut T) -> Result<()>,
    ) -> Result<Option<u64>> {
        self.batch_undoable(label, |b| {
            let mut item: T = b.saved(id)?;
            change(&mut item)?;
            item.set_id(id.into());
            b.put_all(&[item]).map(drop)
        })
        .map(|((), change)| change)
    }
    /// Save several kinds of things as one step: all of it or, when `f` fails, nothing. Undone as one step
    /// (when `label` is given).
    pub fn batch<R>(&self, label: &str, f: impl FnOnce(&mut Batch<'_>) -> Result<R>) -> Result<R> {
        self.batch_undoable(label, f).map(|(r, _)| r)
    }
    /// [`Store::batch`], with the number to give [`Store::undo`] to put this step back; `None` when it changed
    /// nothing.
    pub fn batch_undoable<R>(
        &self,
        label: &str,
        f: impl FnOnce(&mut Batch<'_>) -> Result<R>,
    ) -> Result<(R, Option<u64>)> {
        self.with(|db| {
            let tx = db.unchecked_transaction()?;
            let mut b = Batch { db: &tx, rows: Vec::new() };
            let r = f(&mut b)?;
            let rows = b.rows;
            tx.commit()?;
            self.items_gen.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            Ok((r, self.keep_undo(label, rows)))
        })
    }
    /// Remove; can be undone, with the number this returns (`None` when nothing was there to remove).
    pub fn remove<T: Item>(&self, ids: &[Id], label: &str) -> Result<Option<u64>> {
        self.with(|db| {
            let tx = db.unchecked_transaction()?;
            let mut rows = Vec::new();
            for id in ids {
                let Some(old) = read_row(&tx, T::KIND, id)? else { continue };
                rows.push((T::KIND.to_string(), id.clone(), Some(old)));
                tx.execute("DELETE FROM item WHERE kind = ?1 AND id = ?2", params![T::KIND, id])?;
            }
            tx.commit()?;
            if !rows.is_empty() {
                self.items_gen.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            }
            Ok(self.keep_undo(label, rows))
        })
    }
    /// Keeps how to put a step back. Returns its number, which is this step's alone whatever is saved next.
    fn keep_undo(&self, label: &str, rows: Vec<(String, String, Option<String>)>) -> Option<u64> {
        if label.is_empty() || rows.is_empty() {
            return None;
        }
        let mut u = self.undo.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let n = self.undos.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        u.push(Undo { n, label: label.into(), rows });
        let extra = u.len().saturating_sub(50);
        u.drain(..extra);
        Some(n)
    }
    /// The number of the newest change that can be put back, whoever made it. To undo a certain change, use the
    /// number that change returned: another may have been made since.
    pub fn newest_change(&self) -> Option<u64> {
        self.undo.lock().ok()?.last().map(|u| u.n)
    }
    /// Put one change back. Returns what was undone.
    pub fn undo(&self, n: u64) -> Result<Option<String>> {
        // The step is only let go of once it was put back: one that failed can be tried again.
        let found = self.undo.lock().ok().and_then(|u| {
            let x = u.iter().find(|x| x.n == n)?;
            Some((x.label.clone(), x.rows.clone()))
        });
        let Some((label, rows)) = found else { return Ok(None) };
        self.with(|db| {
            let tx = db.unchecked_transaction()?;
            for (kind, id, json) in rows.iter().rev() {
                match json {
                    Some(j) => write_row(&tx, kind, id, j)?,
                    None => {
                        tx.execute("DELETE FROM item WHERE kind = ?1 AND id = ?2", params![kind, id])?;
                    }
                }
            }
            // Already undone by another caller meanwhile: not again.
            let mut u = self.undo.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(at) = u.iter().position(|x| x.n == n) else { return Ok(None) };
            tx.commit()?;
            self.items_gen.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            u.remove(at);
            Ok(Some(label))
        })
    }

    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        Ok(self.setting_json(key)?.and_then(|j| serde_json::from_str(&j).ok()))
    }
    /// A read before an edit must distinguish missing data from data we cannot decode.
    pub(crate) fn checked_setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        Ok(self.setting_json(key)?.map(|j| serde_json::from_str(&j)).transpose()?)
    }
    fn setting_json(&self, key: &str) -> Result<Option<String>> {
        self.with(|db| {
            let j: Option<String> =
                db.query_row("SELECT json FROM setting WHERE key = ?1", [key], |r| r.get(0)).optional()?;
            Ok(j)
        })
    }
    pub fn set_setting<T: Serialize>(&self, key: &str, v: &T) -> Result<()> {
        self.with(|db| {
            db.execute(
                "INSERT INTO setting (key, json) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET json = ?2",
                params![key, serde_json::to_string(v)?],
            )?;
            Ok(())
        })
    }
    pub fn clear_setting(&self, key: &str) -> Result<()> {
        self.with(|db| {
            db.execute("DELETE FROM setting WHERE key = ?1", [key])?;
            Ok(())
        })
    }
    /// Whether any saved thing or setting holds `text`, as it is written in the file: rows that can't be read
    /// any more count too. The setting `except` is left out.
    pub fn mentions(&self, text: &str, except: &str) -> Result<bool> {
        self.with(|db| {
            let found: Option<i64> = db
                .query_row(
                    "SELECT 1 FROM item WHERE instr(json, ?1) > 0
                     UNION ALL SELECT 1 FROM setting WHERE key != ?2 AND instr(json, ?1) > 0 LIMIT 1",
                    params![text, except],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(found.is_some())
        })
    }
    /// The settings whose key starts with `prefix`, each by what comes after that. One that can't be read is null.
    pub(crate) fn settings_under(&self, prefix: &str) -> Result<Vec<(String, serde_json::Value)>> {
        self.with(|db| {
            // From the prefix to the last key that can start with it.
            let mut q = db.prepare_cached(
                "SELECT substr(key, length(?1) + 1), json FROM setting
                 WHERE key >= ?1 AND key < ?1 || char(1114111)",
            )?;
            let rows = q.query_map([prefix], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            let mut out = Vec::new();
            for r in rows {
                let (name, json) = r?;
                out.push((name, serde_json::from_str(&json).unwrap_or_default()));
            }
            Ok(out)
        })
    }
    pub fn settings(&self) -> Result<Vec<(String, serde_json::Value)>> {
        self.with(|db| {
            let mut q = db.prepare_cached("SELECT key, json FROM setting")?;
            let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            let mut out = Vec::new();
            for r in rows {
                let (k, j) = r?;
                if let Ok(v) = serde_json::from_str(&j) {
                    out.push((k, v));
                }
            }
            Ok(out)
        })
    }

    /// Remember a command that was run. Lines that look like they hold a secret are not kept.
    pub fn add_history(&self, host: &str, command: &str, at: i64) -> Result<()> {
        let c = command.trim();
        if c.is_empty() || c.len() > 4096 || command.starts_with(' ') || looks_secret(c) {
            return Ok(());
        }
        self.with(|db| {
            // One step: the command is never lost between taking the old line out and adding the new one.
            let tx = db.unchecked_transaction()?;
            tx.execute("DELETE FROM history WHERE host = ?1 AND command = ?2", params![host, c])?;
            tx.execute("INSERT INTO history (host, command, at) VALUES (?1, ?2, ?3)", params![host, c, at])?;
            tx.execute(
                "DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY id DESC LIMIT 5000)",
                [],
            )?;
            tx.commit()?;
            Ok(())
        })
    }
    /// Commands that contain `text`, newest first; this host's come first.
    /// Commands used on one host. What one server showed is never offered on another.
    pub fn history(&self, host: &str, text: &str, limit: usize) -> Result<Vec<String>> {
        self.with(|db| {
            let mut q = db.prepare_cached(
                "SELECT command, MAX(id) AS n FROM history
                 WHERE host = ?1 AND (instr(lower(command), lower(?2)) > 0 OR ?2 = '') GROUP BY command
                 ORDER BY n DESC LIMIT ?3",
            )?;
            let rows = q.query_map(params![host, text, limit as i64], |r| r.get::<_, String>(0))?;
            Ok(rows.collect::<std::result::Result<_, _>>()?)
        })
    }
    pub fn clear_history(&self) -> Result<()> {
        self.with(|db| {
            db.execute("DELETE FROM history", [])?;
            Ok(())
        })
    }

    pub fn put_log(&self, l: &crate::logs::LogEntry) -> Result<()> {
        self.with(|db| {
            db.execute(
                "INSERT OR REPLACE INTO log (id, host, label, started, ended, path, bookmarked, comment)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![l.id, l.host, l.label, l.started, l.ended, l.path, l.bookmarked, l.comment],
            )?;
            Ok(())
        })
    }
    pub fn logs(&self) -> Result<Vec<crate::logs::LogEntry>> {
        self.with(|db| {
            let mut q = db.prepare_cached(
                "SELECT id, host, label, started, ended, path, bookmarked, comment FROM log ORDER BY started DESC",
            )?;
            let rows = q.query_map([], |r| {
                Ok(crate::logs::LogEntry {
                    id: r.get(0)?,
                    host: r.get(1)?,
                    label: r.get(2)?,
                    started: r.get(3)?,
                    ended: r.get(4)?,
                    path: r.get(5)?,
                    bookmarked: r.get(6)?,
                    comment: r.get(7)?,
                })
            })?;
            Ok(rows.collect::<std::result::Result<_, _>>()?)
        })
    }
    pub fn remove_log(&self, id: &str) -> Result<()> {
        self.with(|db| {
            db.execute("DELETE FROM log WHERE id = ?1", [id])?;
            Ok(())
        })
    }
}

/// Changes made together, by [`Store::batch`].
pub struct Batch<'a> {
    db: &'a Connection,
    /// How to put each row back.
    rows: Vec<(String, String, Option<String>)>,
}

impl Batch<'_> {
    /// What is saved under this id, for a change that mustn't make it again or write over what can't be read.
    pub fn saved<T: Item>(&self, id: &str) -> Result<T> {
        let json = read_row(self.db, T::KIND, id)?.ok_or_else(|| Error::NotFound(id.into()))?;
        Ok(serde_json::from_str(&json)?)
    }
    /// Save; a thing without an id gets one. What is saved already, as it is, isn't written again.
    pub fn put_all<T: Item>(&mut self, items: &[T]) -> Result<Vec<Id>> {
        let mut ids = Vec::with_capacity(items.len());
        for it in items {
            let mut it = it.clone();
            if it.id().is_empty() {
                it.set_id(new_id());
            }
            let id = it.id().to_string();
            let json = serde_json::to_string(&it)?;
            let old = read_row(self.db, T::KIND, &id)?;
            if old.as_deref() != Some(json.as_str()) {
                write_row(self.db, T::KIND, &id, &json)?;
                self.rows.push((T::KIND.to_string(), id.clone(), old));
            }
            ids.push(id);
        }
        Ok(ids)
    }
}

fn read_row(db: &Connection, kind: &str, id: &str) -> Result<Option<String>> {
    let mut q = db.prepare_cached("SELECT json FROM item WHERE kind = ?1 AND id = ?2")?;
    Ok(q.query_row(params![kind, id], |r| r.get(0)).optional()?)
}
fn write_row(db: &Connection, kind: &str, id: &str, json: &str) -> Result<()> {
    db.execute(
        "INSERT INTO item (kind, id, json) VALUES (?1, ?2, ?3) ON CONFLICT (kind, id) DO UPDATE SET json = ?3",
        params![kind, id, json],
    )?;
    Ok(())
}

/// Ways of giving a secret on a command line that a plain word doesn't catch: `sshpass -p`, `mysql -pX`, a
/// password in an address, `curl -u name:password`, SQL's `IDENTIFIED BY '...'` and `PASSWORD '...'`, and
/// OpenSSL's `-passin pass:...`.
static SECRET_SHAPES: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
    regex::Regex::new(
        r#"(?i)(sshpass\s+-p|mysql\S*\s.*-p\S|://[^/\s:]+:[^@\s]+@|\s(-u|--user)[\s=]+[^\s:]+:\S|identified\s+by\s|\bpassword\s+['"]|-pass(in|out)\s+pass:)"#,
    )
    .ok()
});

/// A command that seems to carry a password or a token.
pub fn looks_secret(c: &str) -> bool {
    let l = c.to_lowercase();
    [
        "password=",
        "passwd=",
        "pass=",
        "pwd=",
        "passphrase",
        "token=",
        "secret=",
        "secret_access_key",
        "client_secret",
        "private_key=",
        "apikey=",
        "api_key=",
        "--password",
        "authorization:",
        "bearer ",
    ]
    .iter()
    .any(|w| l.contains(w))
        || ["AKIA", "AIza", "ghp_", "gho_", "github_pat_", "glpat-", "xoxb-", "xoxp-", "xoxa-", "sk-ant-", "-----BEGIN"]
            .iter()
            .any(|w| c.contains(w))
        // Unreadable when built: nothing is kept rather than everything.
        || SECRET_SHAPES.as_ref().is_none_or(|r| r.is_match(c))
}

/// The keys known for a server (`host_name`), found in SQL rather than by reading every row. `None` when one of
/// its rows can't be read: then nothing can be said about it.
fn known_keys(db: &Connection, name: &str) -> Result<Option<Vec<KnownHost>>> {
    // Rows are written by serde_json, compactly, so the host field appears exactly like this.
    let field = format!("\"host\":{}", serde_json::to_string(name)?);
    let mut q =
        db.prepare_cached("SELECT json FROM item WHERE kind = ?1 AND instr(json, ?2) > 0 ORDER BY id")?;
    let rows = q.query_map(params![KnownHost::KIND, field], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for r in rows {
        match serde_json::from_str::<KnownHost>(&r?) {
            Ok(k) if k.host == name => out.push(k),
            Ok(_) => {}
            Err(_) => return Ok(None),
        }
    }
    Ok(Some(out))
}

impl Store {
    /// The key kept for a server under one algorithm, as it was remembered.
    pub fn known_key(&self, host: &str, port: u16, algorithm: &str) -> Option<String> {
        let name = host_name(host, port);
        let mine = self.with(|db| known_keys(db, &name)).ok().flatten()?;
        mine.into_iter().find(|k| k.algorithm == algorithm).map(|k| k.key)
    }
}

impl KnownHosts for Store {
    fn check(&self, host: &str, port: u16, algorithm: &str, key: &str) -> Known {
        let name = host_name(host, port);
        // A key that was saved but can't be read is not a first meeting.
        let Ok(Some(mine)) = self.with(|db| known_keys(db, &name)) else { return Known::Unreadable };
        crate::session::judge(mine.iter().map(|k| (k.algorithm.as_str(), k.key.as_str())), algorithm, key)
    }
    fn remember(&self, host: &str, port: u16, algorithm: &str, key: &str) -> Result<()> {
        let name = host_name(host, port);
        // The old key goes and the new one comes in one step: never neither, never both.
        self.batch("", |b| {
            for old in known_keys(b.db, &name)?.unwrap_or_default() {
                if old.algorithm == algorithm {
                    b.db.execute(
                        "DELETE FROM item WHERE kind = ?1 AND id = ?2",
                        params![KnownHost::KIND, old.id],
                    )?;
                }
            }
            b.put_all(&[KnownHost {
                id: String::new(),
                host: name.clone(),
                algorithm: algorithm.into(),
                key: key.into(),
                added: 0,
            }])
        })?;
        Ok(())
    }
    fn algorithms(&self, host: &str, port: u16) -> Vec<String> {
        let name = host_name(host, port);
        let mine = self.with(|db| known_keys(db, &name)).ok().flatten().unwrap_or_default();
        mine.into_iter().map(|k| k.algorithm).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saves_finds_removes_and_undoes() {
        let s = Store::memory().unwrap();
        let id = s.put(&Host { label: "web".into(), ..Default::default() }).unwrap();
        assert_eq!(s.get::<Host>(&id).unwrap().unwrap().label, "web");
        s.remove::<Host>(std::slice::from_ref(&id), "Removed web").unwrap();
        assert!(s.all::<Host>().unwrap().is_empty());
        let n = s.newest_change().unwrap();
        assert_eq!(s.undo(n).unwrap().as_deref(), Some("Removed web"));
        assert_eq!(s.all::<Host>().unwrap().len(), 1);
        assert_eq!(s.undo(n).unwrap(), None);
        assert_eq!(s.newest_change(), None);
    }
    #[test]
    fn an_edit_changes_only_what_is_there_and_can_be_read() {
        let s = Store::memory().unwrap();
        let id = s.put(&Group { name: "old".into(), ..Default::default() }).unwrap();
        let rename = |s: &Store, id: &str| s.edit::<Group>(id, "Renamed", |g| g.name = "new".into());
        s.edit::<Group>(&id, "Renamed", |g| {
            g.name = "new".into();
            g.id = "another".into();
        })
        .unwrap();
        let all = s.all::<Group>().unwrap();
        assert_eq!((all.len(), all[0].id.as_str(), all[0].name.as_str()), (1, id.as_str(), "new"));
        s.undo(s.newest_change().unwrap()).unwrap();
        assert_eq!(s.get::<Group>(&id).unwrap().unwrap().name, "old");

        s.remove::<Group>(std::slice::from_ref(&id), "").unwrap();
        for gone in [id.as_str(), ""] {
            assert!(matches!(rename(&s, gone), Err(Error::NotFound(_))));
        }
        assert!(s.all::<Group>().unwrap().is_empty());

        s.with(|db| write_row(db, Group::KIND, &id, "{damaged")).unwrap();
        assert!(rename(&s, &id).is_err());
        assert_eq!(s.with(|db| read_row(db, Group::KIND, &id)).unwrap().as_deref(), Some("{damaged"));
        assert_eq!(s.newest_change(), None);
    }
    /// Work that took time changes only what it found out, on what is saved when it is done; it may refuse once it
    /// sees what is saved now, and then writes nothing at all.
    #[test]
    fn a_late_change_goes_on_what_is_saved_now_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("sy-store-{}", new_id()));
        let p = dir.join("p.db");
        let s = Store::open(&p).unwrap();
        let id =
            s.put(&Host { label: "web".into(), address: "10.0.0.1".into(), ..Default::default() }).unwrap();
        // Read before the work began, as the work would have done.
        let before = s.get::<Host>(&id).unwrap().unwrap();
        // Meanwhile the person renames it, from another connection to the same file as well.
        s.edit::<Host>(&id, "Renamed", |h| h.label = "web-1".into()).unwrap();
        Store::open(&p).unwrap().edit::<Host>(&id, "", |h| h.os = "linux".into()).unwrap();
        // The work is done: only what it found is changed, on what is saved now.
        let change = s
            .try_edit::<Host>(&id, "Noted", |h| {
                assert_eq!(h.address, before.address);
                h.last_used = 7;
                Ok(())
            })
            .unwrap();
        assert!(change.is_some());
        let now = s.get::<Host>(&id).unwrap().unwrap();
        assert_eq!((now.label.as_str(), now.os.as_str(), now.last_used), ("web-1", "linux", 7));
        // Nothing to change: nothing written, nothing to undo.
        assert_eq!(
            s.try_edit::<Host>(&id, "Noted", |h| {
                h.last_used = 7;
                Ok(())
            })
            .unwrap(),
            None
        );
        // Refused once it saw what is saved now: nothing written, not even what it changed before refusing.
        let newest = s.newest_change();
        let refused = s.try_edit::<Host>(&id, "Changed", |h| {
            h.label = "never".into();
            Err(Error::Invalid("the host was changed".into()))
        });
        assert!(matches!(refused, Err(Error::Invalid(_))));
        assert_eq!(s.get::<Host>(&id).unwrap().unwrap(), now);
        assert_eq!(s.newest_change(), newest);
        // Removed meanwhile: not made again.
        s.remove::<Host>(std::slice::from_ref(&id), "").unwrap();
        assert!(matches!(s.try_edit::<Host>(&id, "", |_| Ok(())), Err(Error::NotFound(_))));
        assert!(s.all::<Host>().unwrap().is_empty());
        // And all of it as it was after the program starts again.
        drop(s);
        assert!(Store::open(&p).unwrap().all::<Host>().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_profile_survives_and_a_newer_one_is_refused() {
        let dir = std::env::temp_dir().join(format!("sy-store-{}", new_id()));
        let p = dir.join("p.db");
        Store::open(&p).unwrap().put(&Group { name: "g".into(), ..Default::default() }).unwrap();
        assert_eq!(Store::open(&p).unwrap().all::<Group>().unwrap().len(), 1);
        Connection::open(&p).unwrap().pragma_update(None, "user_version", 99).unwrap();
        assert!(Store::open(&p).is_err());
    }
    #[test]
    fn history_finds_but_never_keeps_secrets() {
        let s = Store::memory().unwrap();
        for (h, c) in [("a", "ls -la"), ("b", "ls /tmp"), ("a", "export TOKEN=abc"), ("a", " hidden")] {
            s.add_history(h, c, 0).unwrap();
        }
        for c in ["curl https://u:p@x.io", "mysql -u r -pabc", "sshpass -p x ssh y", "echo ghp_abc"] {
            s.add_history("a", c, 0).unwrap();
        }
        assert_eq!(s.history("a", "LS", 9).unwrap(), ["ls -la"]);
        assert_eq!(s.history("b", "", 9).unwrap(), ["ls /tmp"]);
    }
    #[test]
    fn more_kinds_of_secrets_are_noticed() {
        for c in [
            "export AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI",
            "aws configure set aws_secret_access_key abc",
            "ssh-keygen -p -N x --passphrase=abc",
            "openssl rsa -passin pass:hunter2",
            "curl -u joe:hunter2 https://x.io",
            "curl --user joe:hunter2 https://x.io",
            "git clone https://oauth2:glpat-abcdef@gitlab.com/x",
            "echo glpat-abcdef1234",
            "slack xoxp-1234-5678",
            "mysql -e \"CREATE USER a IDENTIFIED BY 'hunter2'\"",
            "psql -c \"ALTER USER a WITH PASSWORD 'hunter2'\"",
            "export GITHUB_TOKEN=abc",
            "export DB_PASS=abc",
        ] {
            assert!(looks_secret(c), "{c}");
        }
        for c in ["ls -la", "curl -u joe https://x.io", "git commit -m 'fix passwords page'", "cd /etc/ssh"] {
            assert!(!looks_secret(c), "{c}");
        }
    }
    #[test]
    fn rows_that_cannot_be_read_are_still_searched() {
        let s = Store::memory().unwrap();
        s.with(|db| {
            write_row(
                db,
                "host",
                "h1",
                r#"{"label":"web","protocol":"from-the-future","password":"vault://p-1"}"#,
            )
        })
        .unwrap();
        s.set_setting("kept", &["vault://p-2"]).unwrap();
        assert!(s.all::<Host>().unwrap().is_empty());
        assert!(s.mentions("\"vault://p-1\"", "kept").unwrap());
        assert!(!s.mentions("\"vault://p-2\"", "kept").unwrap());
        assert!(s.mentions("\"vault://p-2\"", "other").unwrap());
    }
    #[test]
    fn a_batch_is_saved_whole_or_not_at_all_and_undone_as_one() {
        let s = Store::memory().unwrap();
        let g = Group { id: "g".into(), name: "g".into(), ..Default::default() };
        let failed = s.batch("Imported", |b| {
            b.put_all(std::slice::from_ref(&g))?;
            Err::<(), _>(Error::Invalid("stopped halfway".into()))
        });
        assert!(failed.is_err());
        assert!(s.all::<Group>().unwrap().is_empty());
        assert_eq!(s.newest_change(), None);
        s.put(&g).unwrap();
        s.batch("Imported", |b| {
            b.put_all(std::slice::from_ref(&g))?;
            b.put_all(&[Host { label: "web".into(), ..Default::default() }])
        })
        .unwrap();
        // Undone together; what was there before and didn't change stays.
        s.undo(s.newest_change().unwrap()).unwrap();
        assert!(s.all::<Host>().unwrap().is_empty());
        assert_eq!(s.all::<Group>().unwrap().len(), 1);
    }
    #[cfg(windows)]
    #[test]
    fn a_file_held_for_a_moment_is_replaced_all_the_same() {
        let dir = std::env::temp_dir().join(format!("sy-held-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("out.json");
        write_private(&p, b"first").unwrap();
        let held = held_for(&p, 100);
        write_private(&p, b"second").unwrap();
        held.join().unwrap();
        let held = held_for(&p, 2_000);
        assert!(write_private(&p, b"third").is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"second");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        held.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn files_are_written_whole() {
        let dir = std::env::temp_dir().join(format!("sy-write-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("out.json");
        write_private(&p, b"first").unwrap();
        write_private(&p, b"second").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"second");
        assert!(write_private(&dir.join("no-such-folder").join("x"), b"x").is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[cfg(unix)]
    #[test]
    fn the_profile_is_private_also_when_it_was_there_before() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("sy-private-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let p = dir.join("p.db");
        Store::open(&p).unwrap();
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_step_that_broke_halfway_does_not_close_the_profile() {
        let s = Store::memory().unwrap();
        let other = s.clone();
        let broke = std::thread::spawn(move || {
            let _ = other.with(|_| -> Result<()> { panic!("broke halfway") });
        })
        .join();
        assert!(broke.is_err());
        s.put(&Group { name: "g".into(), ..Default::default() }).unwrap();
        assert_eq!(s.all::<Group>().unwrap().len(), 1);
    }
    #[test]
    fn server_keys_are_kept_and_changes_noticed() {
        let s = Store::memory().unwrap();
        s.remember("Web", 22, "ssh-ed25519", "K1").unwrap();
        assert_eq!(s.check("web", 22, "ssh-ed25519", "K1"), Known::Yes);
        assert!(matches!(s.check("web", 22, "ssh-ed25519", "K2"), Known::Changed(_)));
        s.remember("web", 22, "ssh-ed25519", "K2").unwrap();
        assert_eq!(s.check("web", 22, "ssh-ed25519", "K2"), Known::Yes);
        assert_eq!(s.all::<KnownHost>().unwrap().len(), 1);
    }
    #[test]
    fn a_saved_key_that_cannot_be_read_is_not_a_first_meeting() {
        let s = Store::memory().unwrap();
        s.remember("other", 22, "ssh-ed25519", "K9").unwrap();
        s.with(|db| write_row(db, "known_host", "k1", r#"{"host":"web","algorithm":7}"#)).unwrap();
        assert_eq!(s.check("web", 22, "ssh-ed25519", "K1"), Known::Unreadable);
        // Other servers are told apart as before.
        assert_eq!(s.check("other", 22, "ssh-ed25519", "K9"), Known::Yes);
        assert_eq!(s.check("new", 22, "ssh-ed25519", "K1"), Known::New);
        assert_eq!(s.algorithms("other", 22), ["ssh-ed25519"]);
    }
    #[test]
    fn each_change_is_undone_by_its_own_number() {
        let s = Store::memory().unwrap();
        let host = |name: &str| Host { id: name.into(), label: name.into(), ..Host::default() };
        let (_, a) = s.batch_undoable("a", |b| b.put_all(&[host("a")])).unwrap();
        let (_, b) = s.batch_undoable("b", |b| b.put_all(&[host("b")])).unwrap();
        // What a change returned is its own, also once another came after it.
        assert_eq!(s.undo(a.unwrap()).unwrap().as_deref(), Some("a"));
        assert!(s.get::<Host>("a").unwrap().is_none() && s.get::<Host>("b").unwrap().is_some());
        // What changes nothing offers nothing, least of all the change before it.
        assert_eq!(s.batch_undoable("again", |t| t.put_all(&[host("b")])).unwrap().1, None);
        assert_eq!(s.remove::<Host>(&["gone".into()], "nothing").unwrap(), None);
        assert_eq!(s.newest_change(), b);
    }
    #[test]
    fn restore_never_offers_a_stale_workspace_after_a_failed_copy() {
        use crate::workspace::{Node, SavedTab, Workspace};
        let s = Store::memory().unwrap();
        assert!(!s.prepare_restore().unwrap());
        let mut w = Workspace {
            id: "last".into(),
            tabs: vec![SavedTab {
                renamed: None,
                active: None,
                selected: false,
                window: 0,
                title: "first".into(),
                color: String::new(),
                pinned: false,
                layout: Node::Pane { id: "a".into() },
                panes: Vec::new(),
                focus_mode: false,
            }],
            ..Default::default()
        };
        s.put(&w).unwrap();
        assert!(s.prepare_restore().unwrap());
        w.tabs.first_mut().unwrap().title = "second".into();
        s.put(&w).unwrap();
        s.with(|db| {
            Ok(db.execute_batch(
                "CREATE TRIGGER no_writes BEFORE INSERT ON item BEGIN SELECT RAISE(ABORT, 'read only'); END;",
            )?)
        })
        .unwrap();
        assert!(s.prepare_restore().is_err());
        assert_eq!(s.get::<Workspace>("previous").unwrap().unwrap().tabs.first().unwrap().title, "first");
    }
    #[test]
    fn a_failed_undo_can_be_tried_again() {
        let s = Store::memory().unwrap();
        let id = s.put(&Host { label: "web".into(), ..Default::default() }).unwrap();
        s.remove::<Host>(std::slice::from_ref(&id), "Removed web").unwrap();
        let n = s.newest_change().unwrap();
        s.with(|db| {
            db.execute_batch(
                "CREATE TRIGGER no_writes BEFORE INSERT ON item BEGIN SELECT RAISE(ABORT, 'read only'); END;",
            )?;
            Ok(())
        })
        .unwrap();
        assert!(s.undo(n).is_err());
        assert_eq!(s.newest_change(), Some(n), "kept for another try");
        s.with(|db| Ok(db.execute_batch("DROP TRIGGER no_writes")?)).unwrap();
        assert_eq!(s.undo(n).unwrap().as_deref(), Some("Removed web"));
        assert_eq!(s.all::<Host>().unwrap().len(), 1);
    }
    #[test]
    fn settings_round_trip() {
        let s = Store::memory().unwrap();
        s.set_setting("a", &5).unwrap();
        assert_eq!(s.setting::<i32>("a").unwrap(), Some(5));
        s.set_setting("list.b", &6).unwrap();
        s.set_setting("list.c", &"seven").unwrap();
        s.set_setting("lists", &8).unwrap();
        let mut under = s.settings_under("list.").unwrap();
        under.sort_by(|(a, _), (b, _)| a.cmp(b));
        let expected = [("b", serde_json::json!(6)), ("c", serde_json::json!("seven"))];
        assert_eq!(under, expected.map(|(name, v)| (name.to_string(), v)));
        s.clear_setting("a").unwrap();
        assert_eq!(s.setting::<i32>("a").unwrap(), None);
    }
}
