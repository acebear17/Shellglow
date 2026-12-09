// SPDX-License-Identifier: GPL-3.0-only
//! How each tool is described to an assistant.

use rmcp::model::{JsonObject, Tool as McpTool, ToolAnnotations};
use serde_json::{Value, json};
use shellglow_core::access::Tool;

fn text(about: &str) -> Value {
    json!({ "type": "string", "description": about })
}

fn number(about: &str, most: u32) -> Value {
    json!({ "type": "integer", "minimum": 1, "maximum": most, "description": about })
}

/// The fields a tool takes: name, shape, and whether it is needed.
fn fields(tool: Tool) -> Vec<(&'static str, Value, bool)> {
    let host = || ("host", text("The host's id, from list_hosts."), true);
    let session = || ("session", text("The session's id, from list_sessions."), true);
    let path = || ("path", text("An absolute path, or one starting with ~/ for the home folder."), true);
    let seconds =
        || ("timeout_seconds", number("Stop waiting after this many seconds (60 by default).", 600), false);
    match tool {
        Tool::ListHosts | Tool::ListSessions | Tool::ListForwards | Tool::ListSnippets => vec![],
        Tool::ReadTerminal => {
            vec![session(), ("lines", number("How many of the last lines (100 by default).", 2000), false)]
        }
        Tool::RunCommand => vec![host(), ("command", text("The shell command to run."), true), seconds()],
        Tool::SendInput => vec![
            session(),
            (
                "text",
                text("What to type. End it with a newline to press Enter, or it waits on the line."),
                true,
            ),
        ],
        Tool::ListFiles => vec![host(), path()],
        Tool::ReadFile => vec![
            host(),
            path(),
            (
                "max_bytes",
                number("Read at most this many bytes from the start (65536 by default).", 262_144),
                false,
            ),
        ],
        Tool::WriteFile => {
            vec![host(), path(), ("content", text("The whole new text of the file, at most 1 MiB."), true)]
        }
        Tool::StartForward | Tool::StopForward => {
            vec![("forward", text("The forward's id, from list_forwards."), true)]
        }
        Tool::RunSnippet => {
            vec![host(), ("snippet", text("The snippet's id, from list_snippets."), true), seconds()]
        }
        Tool::OpenSession => vec![host()],
        Tool::CloseSession => vec![session()],
        Tool::UploadFile | Tool::DownloadFile => vec![
            host(),
            (
                "local",
                text(
                    "An absolute path on this computer, inside a folder the person shared with AI programs.",
                ),
                true,
            ),
            ("remote", text("An absolute path on the server, or one starting with ~/."), true),
        ],
        Tool::DeleteFile => vec![host(), path()],
    }
}

fn about(tool: Tool) -> (&'static str, &'static str) {
    match tool {
        Tool::ListHosts => ("List hosts", "List the servers shared with you, with their ids."),
        Tool::ListSessions => (
            "List sessions",
            "List the terminal sessions that are open now and shared with you, with their ids.",
        ),
        Tool::ReadTerminal => (
            "Read terminal",
            "Read the last lines of an open terminal session. Passwords, keys and tokens are replaced with [redacted].",
        ),
        Tool::RunCommand => (
            "Run command",
            "Run a shell command on a server, apart from any open terminal, and get its output. The person may be \
             asked first, and some commands are refused. Simple commands without variables, wildcards or $( ) are \
             the least likely to need a question.",
        ),
        Tool::SendInput => (
            "Send input",
            "Type text into an open terminal session, as if at the keyboard. The person may be asked first. Use \
             read_terminal afterwards to see what happened.",
        ),
        Tool::ListFiles => ("List files", "List what is in a folder on a server."),
        Tool::ReadFile => (
            "Read file",
            "Read a text file on a server. Files that hold passwords or keys are refused, and secrets in other \
             files are replaced with [redacted].",
        ),
        Tool::WriteFile => (
            "Write file",
            "Create a text file on a server or replace its whole content. The person may be asked first. Text \
             containing [redacted] is refused, because writing it would destroy the hidden value.",
        ),
        Tool::ListForwards => {
            ("List forwards", "List the saved port forwards shared with you, with their ids.")
        }
        Tool::StartForward => ("Start forward", "Start a saved port forward. The person may be asked first."),
        Tool::StopForward => ("Stop forward", "Stop a running port forward. The person may be asked first."),
        Tool::ListSnippets => ("List snippets", "List the saved command snippets, with their ids."),
        Tool::RunSnippet => (
            "Run snippet",
            "Run a saved snippet on a server and get its output. It is checked like any other command.",
        ),
        Tool::OpenSession => (
            "Open session",
            "Open a terminal session to a saved host, shown to the person as a tab. Returns the session's id. The \
             person may be asked first.",
        ),
        Tool::CloseSession => {
            ("Close session", "Close an open terminal session. The person may be asked first.")
        }
        Tool::UploadFile => (
            "Upload file",
            "Send a file from this computer to a server. The file must be in a folder the person shared with AI \
             programs. The person may be asked first.",
        ),
        Tool::DownloadFile => (
            "Download file",
            "Fetch a file from a server into a new file on this computer, in a folder the person shared with AI \
             programs. An existing file is never replaced. Files that hold passwords or keys are refused. The \
             person may be asked first.",
        ),
        Tool::DeleteFile => (
            "Delete file",
            "Remove one file (never a folder) on a server. Files that hold keys or protect the account are \
             refused. The person may be asked first.",
        ),
    }
}

/// The description of a tool.
pub fn describe(tool: Tool) -> McpTool {
    let mut properties = JsonObject::new();
    let mut required = Vec::new();
    for (name, shape, needed) in fields(tool) {
        properties.insert(name.into(), shape);
        if needed {
            required.push(Value::from(name));
        }
    }
    let mut schema = JsonObject::new();
    schema.insert("type".into(), "object".into());
    schema.insert("properties".into(), Value::Object(properties));
    schema.insert("required".into(), Value::Array(required));
    schema.insert("additionalProperties".into(), false.into());
    let (title, what) = about(tool);
    let hints = ToolAnnotations::with_title(title)
        .read_only(tool.only_reads())
        .destructive(matches!(
            tool,
            Tool::RunCommand
                | Tool::SendInput
                | Tool::WriteFile
                | Tool::RunSnippet
                | Tool::UploadFile
                | Tool::DeleteFile
                | Tool::CloseSession
        ))
        .idempotent(
            tool.only_reads() || matches!(tool, Tool::StartForward | Tool::StopForward | Tool::WriteFile),
        )
        .open_world(true);
    McpTool::new(tool.id(), what, schema).with_title(title).with_annotations(hints)
}
