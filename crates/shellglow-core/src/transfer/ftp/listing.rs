// SPDX-License-Identifier: GPL-3.0-only
//! Reading the folder listings FTP servers send: the modern form, Unix `ls` and DOS `dir`.

use crate::fs::{Entry, EntryKind};
use time::{Date, Month, OffsetDateTime, Time};

pub(super) fn unix_time(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Option<i64> {
    let date = Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()?;
    let time = Time::from_hms(hour, minute, second.min(59)).ok()?;
    Some(date.with_time(time).assume_utc().unix_timestamp())
}

/// `20240228101500` or with fractions, always UTC.
pub(super) fn compact_time(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<u8>().ok();
    unix_time(s.get(..4)?.parse().ok()?, n(4, 6)?, n(6, 8)?, n(8, 10)?, n(10, 12)?, n(12, 14)?)
}

/// One MLSD line. The folder itself and its parent are left out, whatever they are called: `type=file;size=5;modify=...; name`.
pub(super) fn parse_mlsd(line: &str) -> Option<Entry> {
    let (_, name) = line.split_once(' ')?;
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    parse_facts(line, name)
}

pub(super) fn parse_facts(line: &str, name: &str) -> Option<Entry> {
    let (facts, _) = line.split_once(' ')?;
    if !facts.ends_with(';') {
        return None;
    }
    let mut kind = None;
    let mut e =
        Entry { name: name.into(), kind: EntryKind::File, size: 0, modified: None, mode: None, owner: None };
    for fact in facts.split(';') {
        let Some((key, value)) = fact.split_once('=') else { continue };
        let lower = value.to_ascii_lowercase();
        match key.to_ascii_lowercase().as_str() {
            "type" => {
                kind = match lower.as_str() {
                    "dir" => Some(EntryKind::Folder),
                    "file" => Some(EntryKind::File),
                    _ if lower.contains("link") => Some(EntryKind::Link),
                    _ => return None,
                }
            }
            "size" => e.size = value.parse().unwrap_or(0),
            "modify" => e.modified = compact_time(value),
            "unix.mode" => e.mode = u32::from_str_radix(value, 8).ok().map(|m| m & 0o7777),
            "unix.owner" | "unix.ownername" => e.owner = Some(value.into()),
            _ => {}
        }
    }
    e.kind = kind?;
    Some(e)
}

/// One LIST line in the Unix or DOS style.
pub(super) fn parse_list(line: &str, now: i64) -> Option<Entry> {
    let dos = line.starts_with(|c: char| c.is_ascii_digit());
    let e = if dos { parse_dos(line) } else { parse_unix(line, now) }?;
    (!e.name.is_empty() && e.name != "." && e.name != "..").then_some(e)
}

/// `02-28-24  10:15PM  <DIR>  name`
fn parse_dos(line: &str) -> Option<Entry> {
    let mut rest = line;
    let (date, time, size) = (word(&mut rest)?, word(&mut rest)?, word(&mut rest)?);
    let mut d = date.split(['-', '/']);
    let (a, b, c) = (d.next()?, d.next()?, d.next()?);
    let (year, month, day) = if a.len() == 4 { (a, b, c) } else { (c, a, b) };
    let mut year: i32 = year.parse().ok()?;
    if year < 100 {
        year += if year < 70 { 2000 } else { 1900 };
    }
    let upper = time.to_ascii_uppercase();
    let (hour, minute) = upper.trim_end_matches(['A', 'P', 'M']).split_once(':')?;
    let mut hour: u8 = hour.parse().ok()?;
    if upper.ends_with("AM") && hour == 12 {
        hour = 0;
    } else if upper.ends_with("PM") && hour < 12 {
        hour += 12;
    }
    let folder = size.eq_ignore_ascii_case("<DIR>");
    let link = size.eq_ignore_ascii_case("<SYMLINKD>") || size.eq_ignore_ascii_case("<JUNCTION>");
    Some(Entry {
        name: rest.trim_start().into(),
        kind: if folder {
            EntryKind::Folder
        } else if link {
            EntryKind::Link
        } else {
            EntryKind::File
        },
        size: if folder || link { 0 } else { size.replace(',', "").parse().ok()? },
        modified: unix_time(year, month.parse().ok()?, day.parse().ok()?, hour, minute.parse().ok()?, 0),
        mode: None,
        owner: None,
    })
}

/// Takes the next word off the front; exactly one space after it is consumed too.
fn word<'a>(rest: &mut &'a str) -> Option<&'a str> {
    let s = rest.trim_start_matches(' ');
    let end = s.find(' ').unwrap_or(s.len());
    let (w, after) = s.split_at(end);
    *rest = after.strip_prefix(' ').unwrap_or(after);
    (!w.is_empty()).then_some(w)
}

fn month_number(name: &str) -> Option<u8> {
    const NAMES: [&str; 12] =
        ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let lower = name.to_ascii_lowercase();
    NAMES.iter().position(|m| *m == lower).and_then(|i| u8::try_from(i + 1).ok())
}

/// `-rw-r--r-- 1 owner group 1234 Feb 28 10:15 name -> target`; the group may be missing.
fn parse_unix(line: &str, now: i64) -> Option<Entry> {
    let mut rest = line;
    let permissions = word(&mut rest)?;
    let kind = match permissions.chars().next()? {
        'd' => EntryKind::Folder,
        'l' => EntryKind::Link,
        '-' => EntryKind::File,
        _ => return None,
    };
    // The words up to the date: links, owner, group, size.
    let mut before = Vec::new();
    let modified = loop {
        if before.len() > 6 {
            return None;
        }
        let mut after = rest;
        let w = word(&mut after)?;
        let mut tail = after;
        let date = match month_number(w) {
            Some(month) => named_date(&mut tail, month, now),
            None => iso_date(w, &mut tail),
        };
        if let Some(when) = date.filter(|_| before.len() >= 2) {
            rest = tail;
            break when;
        }
        before.push(w);
        rest = after;
    };
    let size = before.last()?.parse().ok()?;
    let mut name = rest;
    if kind == EntryKind::Link {
        name = name.split_once(" -> ").map_or(name, |(n, _)| n);
    }
    Some(Entry {
        name: name.into(),
        kind,
        size: if kind == EntryKind::Folder { 0 } else { size },
        modified: Some(modified),
        mode: mode_bits(permissions),
        owner: if before.len() >= 3 { before.get(1).map(|o| (*o).to_string()) } else { None },
    })
}

fn named_date(rest: &mut &str, month: u8, now: i64) -> Option<i64> {
    let day: u8 = word(rest)?.parse().ok()?;
    let last = word(rest)?;
    let Some((hour, minute)) = last.split_once(':') else {
        return unix_time(last.parse().ok()?, month, day, 0, 0, 0);
    };
    // Without a year the date is within the last year.
    let year = OffsetDateTime::from_unix_timestamp(now).ok()?.year();
    let (hour, minute) = (hour.parse().ok()?, minute.parse().ok()?);
    unix_time(year, month, day, hour, minute, 0)
        .filter(|t| *t <= now + 86_400)
        .or_else(|| unix_time(year - 1, month, day, hour, minute, 0))
}

fn iso_date(date: &str, rest: &mut &str) -> Option<i64> {
    let mut d = date.split('-');
    let (year, month, day) = (d.next()?, d.next()?, d.next()?);
    let (hour, minute) = word(rest)?.split_once(':')?;
    unix_time(
        year.parse().ok()?,
        month.parse().ok()?,
        day.parse().ok()?,
        hour.parse().ok()?,
        minute.get(..2)?.parse().ok()?,
        0,
    )
}

fn mode_bits(permissions: &str) -> Option<u32> {
    let bits: Vec<char> = permissions.chars().skip(1).take(9).collect();
    if bits.len() != 9 {
        return None;
    }
    let mut mode = 0;
    for (i, c) in bits.iter().enumerate() {
        if matches!(c, 'r' | 'w' | 'x' | 's' | 't') {
            mode |= 0o400 >> i;
        }
        if matches!(c, 's' | 'S' | 't' | 'T') {
            mode |= 0o4000 >> (i / 3);
        }
    }
    Some(mode)
}
