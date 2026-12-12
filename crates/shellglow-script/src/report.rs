// SPDX-License-Identifier: GPL-3.0-only
//! Report formats. Every value a script puts in a report is untrusted: HTML is escaped, Markdown cells can't
//! break the table, and CSV cells that a spreadsheet would read as a formula are made plain text.

use crate::protocol::{ReportData, ReportFormat};
use serde_json::Value;

fn text(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// A CSV field. Text starting with `=`, `+`, `-`, `@`, tab or carriage return is prefixed with `'` so a
/// spreadsheet shows it rather than running it (OWASP "CSV injection"). Numbers stay numbers.
pub fn csv_field(v: Option<&Value>) -> String {
    let mut s = text(v);
    if matches!(v, Some(Value::String(_))) && s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        s.insert(0, '\'');
    }
    if s.contains([',', '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

pub fn to_csv(r: &ReportData) -> String {
    let mut out = String::new();
    let head: Vec<String> = r.columns.iter().map(|c| csv_field(Some(&Value::String(c.clone())))).collect();
    out.push_str(&head.join(","));
    out.push_str("\r\n");
    for row in &r.rows {
        let cells: Vec<String> = r.columns.iter().map(|c| csv_field(row.get(c))).collect();
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}

pub fn to_json(r: &ReportData) -> String {
    let rows: Vec<Value> = r
        .rows
        .iter()
        .map(|row| {
            let mut m = serde_json::Map::new();
            for c in &r.columns {
                m.insert(c.clone(), row.get(c).cloned().unwrap_or(Value::Null));
            }
            Value::Object(m)
        })
        .collect();
    let doc = serde_json::json!({ "title": r.title, "columns": r.columns, "rows": rows });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

fn md_cell(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '|' => out.push_str("\\|"),
            '\\' => out.push_str("\\\\"),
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

pub fn to_markdown(r: &ReportData) -> String {
    let mut out = String::new();
    if !r.title.is_empty() {
        out.push_str(&format!("# {}\n\n", md_cell(&r.title)));
    }
    let cols: Vec<String> = r.columns.iter().map(|c| md_cell(c)).collect();
    out.push_str(&format!("| {} |\n", cols.join(" | ")));
    out.push_str(&format!("|{}\n", " --- |".repeat(cols.len().max(1))));
    for row in &r.rows {
        let cells: Vec<String> = r.columns.iter().map(|c| md_cell(&text(row.get(c)))).collect();
        out.push_str(&format!("| {} |\n", cells.join(" | ")));
    }
    out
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
pub fn to_html(r: &ReportData) -> String {
    let title = html_escape(if r.title.is_empty() { "Report" } else { &r.title });
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n\
         <title>{title}</title>\n<style>body{{font-family:system-ui,sans-serif;margin:2rem}}\
         table{{border-collapse:collapse}}th,td{{border:1px solid #999;padding:.3rem .6rem;text-align:left;\
         vertical-align:top;white-space:pre-wrap}}th{{background:#eee}}</style>\n</head>\n<body>\n<h1>{title}</h1>\n<table>\n<thead><tr>"
    );
    for c in &r.columns {
        out.push_str(&format!("<th>{}</th>", html_escape(c)));
    }
    out.push_str("</tr></thead>\n<tbody>\n");
    for row in &r.rows {
        out.push_str("<tr>");
        for c in &r.columns {
            out.push_str(&format!("<td>{}</td>", html_escape(&text(row.get(c)))));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody>\n</table>\n</body>\n</html>\n");
    out
}

pub fn render(r: &ReportData, f: ReportFormat) -> String {
    match f {
        ReportFormat::Csv => to_csv(r),
        ReportFormat::Json => to_json(r),
        ReportFormat::Markdown => to_markdown(r),
        ReportFormat::Html => to_html(r),
    }
}
