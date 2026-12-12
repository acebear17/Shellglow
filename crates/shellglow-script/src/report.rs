// SPDX-License-Identifier: GPL-3.0-only
//! Report formats. Every value a script puts in a report is untrusted: HTML is escaped, Markdown cells can't
//! break the table, and CSV cells that a spreadsheet would read as a formula are made plain text.
//!
//! A few wide rows can make a far larger document than they are themselves, since every row shows every column.
//! So each format is written against a limit, and stops there.

use crate::protocol::{ReportData, ReportFormat};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, SerializeStruct, Serializer};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// The document would be larger than its limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

/// Text that grows up to a limit.
struct Out {
    text: Vec<u8>,
    max: usize,
}

impl Out {
    fn new(max: usize) -> Self {
        Self { text: Vec::new(), max }
    }
    fn push(&mut self, s: &str) -> Result<(), TooLarge> {
        if s.len() > self.max.saturating_sub(self.text.len()) {
            return Err(TooLarge);
        }
        self.text.extend_from_slice(s.as_bytes());
        Ok(())
    }
    fn done(self) -> Result<String, TooLarge> {
        String::from_utf8(self.text).map_err(|_| TooLarge)
    }
}

impl std::io::Write for Out {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if b.len() > self.max.saturating_sub(self.text.len()) {
            return Err(std::io::Error::other("too large"));
        }
        self.text.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn text(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// What a spreadsheet may take for the start of a formula, the full-width forms some languages use included.
const FORMULA: [char; 10] = ['=', '+', '-', '@', '\t', '\r', '＝', '＋', '－', '＠'];

/// A CSV field. Text starting like a formula (`=`, `+`, `-`, `@`, tab or carriage return) is prefixed with `'`
/// so a spreadsheet shows it rather than running it (OWASP "CSV injection"). Numbers stay numbers.
pub fn csv_field(v: Option<&Value>) -> String {
    let mut s = text(v);
    if matches!(v, Some(Value::String(_))) && s.starts_with(FORMULA) {
        s.insert(0, '\'');
    }
    if s.contains([',', '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

pub fn to_csv(r: &ReportData, max: usize) -> Result<String, TooLarge> {
    let mut out = Out::new(max);
    for (i, c) in r.columns.iter().enumerate() {
        out.push(if i > 0 { "," } else { "" })?;
        out.push(&csv_field(Some(&Value::String(c.clone()))))?;
    }
    out.push("\r\n")?;
    for row in &r.rows {
        for (i, c) in r.columns.iter().enumerate() {
            out.push(if i > 0 { "," } else { "" })?;
            out.push(&csv_field(row.get(c)))?;
        }
        out.push("\r\n")?;
    }
    out.done()
}

/// The report as JSON, written row by row rather than built first.
struct Document<'a>(&'a ReportData, Vec<&'a str>);
struct Rows<'a>(&'a [Map<String, Value>], &'a [&'a str]);
struct Row<'a>(&'a Map<String, Value>, &'a [&'a str]);

impl Serialize for Document<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut d = s.serialize_struct("report", 3)?;
        d.serialize_field("title", &self.0.title)?;
        d.serialize_field("columns", &self.0.columns)?;
        d.serialize_field("rows", &Rows(&self.0.rows, &self.1))?;
        d.end()
    }
}
impl Serialize for Rows<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut rows = s.serialize_seq(Some(self.0.len()))?;
        for r in self.0 {
            rows.serialize_element(&Row(r, self.1))?;
        }
        rows.end()
    }
}
impl Serialize for Row<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut row = s.serialize_map(Some(self.1.len()))?;
        for c in self.1 {
            row.serialize_entry(c, self.0.get(*c).unwrap_or(&Value::Null))?;
        }
        row.end()
    }
}

pub fn to_json(r: &ReportData, max: usize) -> Result<String, TooLarge> {
    let mut out = Out::new(max);
    // A column named twice is still one key.
    let mut seen = HashSet::new();
    let keys = r.columns.iter().map(String::as_str).filter(|c| seen.insert(*c)).collect();
    serde_json::to_writer_pretty(&mut out, &Document(r, keys)).map_err(|_| TooLarge)?;
    out.done()
}

fn md_cell(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '|' => out.push_str("\\|"),
            '\\' => out.push_str("\\\\"),
            // The line feed after it makes the break.
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => out.push_str("<br>"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '`' | '*' | '_' | '[' | ']' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

pub fn to_markdown(r: &ReportData, max: usize) -> Result<String, TooLarge> {
    let mut out = Out::new(max);
    if !r.title.is_empty() {
        out.push(&format!("# {}\n\n", md_cell(&r.title)))?;
    }
    out.push("|")?;
    for c in &r.columns {
        out.push(&format!(" {} |", md_cell(c)))?;
    }
    out.push(if r.columns.is_empty() { "  |\n|" } else { "\n|" })?;
    for _ in 0..r.columns.len().max(1) {
        out.push(" --- |")?;
    }
    out.push("\n")?;
    for row in &r.rows {
        out.push(if r.columns.is_empty() { "|  |" } else { "|" })?;
        for c in &r.columns {
            out.push(&format!(" {} |", md_cell(&text(row.get(c)))))?;
        }
        out.push("\n")?;
    }
    out.done()
}

/// Escapes text for HTML content and attribute values.
pub fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// A self-contained page: no scripts, no remote content (a Content-Security-Policy forbids both).
pub fn to_html(r: &ReportData, max: usize) -> Result<String, TooLarge> {
    let title = html_escape(if r.title.is_empty() { "Report" } else { &r.title });
    let mut out = Out::new(max);
    out.push(&format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n\
         <title>{title}</title>\n<style>body{{font-family:system-ui,sans-serif;margin:2rem}}\
         table{{border-collapse:collapse}}th,td{{border:1px solid #999;padding:.3rem .6rem;text-align:left;\
         vertical-align:top;white-space:pre-wrap}}th{{background:#eee}}</style>\n</head>\n<body>\n<h1>{title}</h1>\n<table>\n<thead><tr>"
    ))?;
    for c in &r.columns {
        out.push(&format!("<th>{}</th>", html_escape(c)))?;
    }
    out.push("</tr></thead>\n<tbody>\n")?;
    for row in &r.rows {
        out.push("<tr>")?;
        for c in &r.columns {
            out.push(&format!("<td>{}</td>", html_escape(&text(row.get(c)))))?;
        }
        out.push("</tr>\n")?;
    }
    out.push("</tbody>\n</table>\n</body>\n</html>\n")?;
    out.done()
}

/// The report in a format, or [`TooLarge`] as soon as it would pass `max` bytes.
pub fn render(r: &ReportData, f: ReportFormat, max: usize) -> Result<String, TooLarge> {
    match f {
        ReportFormat::Csv => to_csv(r, max),
        ReportFormat::Json => to_json(r, max),
        ReportFormat::Markdown => to_markdown(r, max),
        ReportFormat::Html => to_html(r, max),
    }
}
