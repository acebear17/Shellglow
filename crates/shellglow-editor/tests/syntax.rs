// SPDX-License-Identifier: GPL-3.0-only
//! Syntax highlighting through its public interface: detection, tokens per language, incremental updates.

/// Named so that `cargo test syntax` runs these too.
#[cfg(test)]
mod syntax {
    use proptest::prelude::*;
    use shellglow_editor::syntax::TokenKind::{self, *};
    use shellglow_editor::syntax::{Highlighter, Language, LanguageRegistry, Span, State, lex_line};
    use shellglow_editor::text::Text;

    fn lang(id: &str) -> Language {
        LanguageRegistry::builtin().get(id).cloned().unwrap_or_else(|| panic!("no language {id}"))
    }

    /// Lexes a text and gives each line's tokens with their kind, without the plain parts.
    fn tokens(id: &str, text: &str) -> Vec<Vec<(std::string::String, TokenKind)>> {
        let lang = lang(id);
        let mut state = State::INITIAL;
        let mut spans = Vec::new();
        text.split('\n')
            .map(|line| {
                state = lex_line(&lang, line, state, &mut spans);
                let word = |s: &Span| line.chars().skip(s.start).take(s.end - s.start).collect();
                spans.iter().map(|s| (word(s), s.kind)).collect()
            })
            .collect()
    }

    /// Checks that each `(text, kind)` is a token of the given line of `text`, in that order.
    #[track_caller]
    fn check(id: &str, text: &str, line: usize, want: &[(&str, TokenKind)]) {
        let all = tokens(id, text);
        let mut rest = all[line].iter();
        for (word, kind) in want {
            assert!(
                rest.any(|(w, k)| w == word && k == kind),
                "{id}: no {word:?} {kind:?} (in order) in {:?}",
                all[line]
            );
        }
    }

    fn kinds(id: &str, line: &str) -> Vec<TokenKind> {
        tokens(id, line)[0].iter().map(|(_, k)| *k).collect()
    }

    // ----- detection -----------------------------------------------------------------------------------------

    #[test]
    fn detects_by_name_and_path() {
        let reg = LanguageRegistry::builtin();
        for (path, id) in [
            ("script.lua", "lua"),
            ("SCRIPT.LUA", "lua"),
            ("a.bash", "bash"),
            (".bashrc", "bash"),
            ("/home/u/.zshrc", "sh"),
            ("install.sh", "sh"),
            (r"C:\tools\setup.ps1", "powershell"),
            ("main.py", "python"),
            ("package.json", "json"),
            ("compose.yml", "yaml"),
            ("playbooks/web.yml", "ansible"),
            ("/srv/ansible/roles/web/tasks/main.yaml", "ansible"),
            ("site.yml", "ansible"),
            ("playbook-db.yml", "ansible"),
            ("Cargo.toml", "toml"),
            ("Cargo.lock", "toml"),
            ("pom.xml", "xml"),
            ("index.html", "html"),
            ("php.ini", "ini"),
            ("dump.sql", "sql"),
            ("README.md", "markdown"),
            ("Dockerfile", "dockerfile"),
            ("Dockerfile.prod", "dockerfile"),
            ("main.tf", "terraform"),
            ("C:/Users/u/.SSH/Config", "ssh_config"),
            ("repo/.Git/CONFIG", "gitconfig"),
            ("/etc/nginx/nginx.conf", "nginx"),
            ("/etc/nginx/conf.d/site.conf", "nginx"),
            ("/etc/apache2/ports.conf", "apache"),
            (".htaccess", "apache"),
            ("sshd.service", "systemd"),
            ("backup.timer", "systemd"),
            ("docker.socket", "systemd"),
            ("/etc/ssh/sshd_config", "ssh_config"),
            ("/home/u/.ssh/config", "ssh_config"),
            (r"C:\Users\u\.ssh\config", "ssh_config"),
            ("repo/.git/config", "gitconfig"),
            (".gitconfig", "gitconfig"),
            ("lib.rs", "rust"),
            ("app.mjs", "javascript"),
            ("app.tsx", "typescript"),
            ("style.css", "css"),
            ("router.ios", "cisco_ios"),
            ("export.rsc", "routeros"),
            ("app.log", "log"),
            ("notes.txt", "plain"),
            ("config", "plain"),
            ("other.conf", "plain"),
            ("", "plain"),
        ] {
            assert_eq!(reg.detect(Some(path), "").id, id, "{path}");
        }
    }

    #[test]
    fn detects_by_first_line() {
        let reg = LanguageRegistry::builtin();
        for (first, id) in [
            ("#!/bin/bash", "bash"),
            ("#!/bin/sh -e", "sh"),
            ("#!/usr/bin/env python3", "python"),
            ("#!/usr/bin/python3.11", "python"),
            ("#!/usr/bin/env -S node --no-warnings", "javascript"),
            ("#!/usr/bin/env lua5.4", "lua"),
            ("#!/usr/bin/env pwsh", "powershell"),
            ("<?xml version=\"1.0\"?>", "xml"),
            ("<!DOCTYPE html>", "html"),
            ("#!", "plain"),
            ("#!/usr/bin/env", "plain"),
            ("{\"a\": 1}", "plain"),
            ("h\u{e9}llo w\u{f6}rld \u{1f600}", "plain"),
        ] {
            assert_eq!(reg.detect(None, first).id, id, "{first}");
            assert_eq!(reg.detect(Some("noextension"), first).id, id, "{first}");
        }
        // The name comes before the first line.
        assert_eq!(reg.detect(Some("a.lua"), "#!/bin/bash").id, "lua");
    }

    #[test]
    fn languages_are_well_formed() {
        let reg = LanguageRegistry::builtin();
        for l in reg.all() {
            assert!(!l.name.is_empty());
            assert_eq!(l.id, l.id.to_lowercase());
            assert!(l.extensions.iter().all(|e| !e.starts_with('.')), "{}", l.id);
        }
        for id in [
            "lua",
            "bash",
            "sh",
            "powershell",
            "python",
            "json",
            "yaml",
            "toml",
            "xml",
            "ini",
            "sql",
            "markdown",
            "dockerfile",
            "terraform",
            "ansible",
            "nginx",
            "apache",
            "systemd",
            "ssh_config",
            "gitconfig",
            "rust",
            "javascript",
            "typescript",
            "css",
            "html",
            "cisco_ios",
            "routeros",
            "log",
            "plain",
        ] {
            assert_eq!(reg.all().filter(|l| l.id == id).count(), 1, "{id}");
        }
    }

    // ----- tokens, language by language ----------------------------------------------------------------------

    #[test]
    fn lua() {
        let want = [Keyword, Keyword, Function, Punctuation, Comment];
        assert_eq!(kinds("lua", "local function f() -- c"), want);
        check("lua", r#"x = "a\n" .. 0x1F"#, 0, &[("=", Operator), ("\\n", Escape), ("0x1F", Number)]);
        check("lua", "print(nil)", 0, &[("print", Builtin), ("nil", Constant)]);
    }

    #[test]
    fn lua_long_brackets() {
        let text = "--[==[ one\n]] still ]=]\nend ]==] local x\ns = [[ a\nb ]] .. 1";
        check("lua", text, 0, &[("--[==[ one", Comment)]);
        check("lua", text, 1, &[("]] still ]=]", Comment)]);
        check("lua", text, 2, &[("end ]==]", Comment), ("local", Keyword)]);
        check("lua", text, 3, &[("[[ a", String)]);
        check("lua", text, 4, &[("b ]]", String), ("1", Number)]);
    }

    #[test]
    fn shells() {
        for id in ["bash", "sh"] {
            let line = "if [ \"$x\" = 1 ]; then # c";
            let want =
                [("if", Keyword), ("$x", Variable), ("1", Number), ("then", Keyword), ("# c", Comment)];
            check(id, line, 0, &want);
            check(
                id,
                "echo ${HOME} $# a#b",
                0,
                &[("echo", Builtin), ("${HOME}", Variable), ("$#", Variable)],
            );
            check(id, "deploy() { NAME=x; }", 0, &[("deploy", Function), ("NAME", Property)]);
            assert!(!kinds(id, "a#b").contains(&Comment));
        }
    }

    #[test]
    fn a_heredoc_ends_at_its_word_alone() {
        check("bash", "cat <<EOF\nEOF \nEOF\nfi", 1, &[("EOF ", String)]);
        check("bash", "cat <<EOF\nEOF \nEOF\nfi", 3, &[("fi", Keyword)]);
        // Shells take off tabs, not spaces; Terraform takes off both.
        check("bash", "cat <<-EOF\n  EOF\n\tEOF\nfi", 1, &[("  EOF", String)]);
        check("bash", "cat <<-EOF\n  EOF\n\tEOF\nfi", 3, &[("fi", Keyword)]);
        check("terraform", "a = <<-EOT\n  x\n  EOT\nb = 1", 3, &[("1", Number)]);
    }

    #[test]
    fn heredocs() {
        let text = "cat <<EOF | grep x\nhi $USER\nEOF\nfi";
        check("bash", text, 0, &[("<<", Operator), ("EOF", String), ("|", Operator)]);
        check("bash", text, 1, &[("hi ", String), ("$USER", Variable)]);
        check("bash", text, 2, &[("EOF", String)]);
        check("bash", text, 3, &[("fi", Keyword)]);

        let quoted = "cat <<-'END'\n\t$not EOF\n\tEND\nfi";
        check("bash", quoted, 1, &[("\t$not EOF", String)]);
        check("bash", quoted, 3, &[("fi", Keyword)]);

        for other in ["x=$((a << b))\nfi", "cat <<< word\nfi", "echo $((1<<2))\nfi"] {
            check("bash", other, 1, &[("fi", Keyword)]);
        }
    }

    #[test]
    fn powershell() {
        let line = "Function Get-Thing { $env:PATH -eq 'a' }";
        let want = [
            ("Function", Keyword),
            ("Get-Thing", Function),
            ("$env:PATH", Variable),
            ("-eq", Operator),
            ("'a'", String),
        ];
        check("powershell", line, 0, &want);
        let block = "<# one\ntwo #> Get-Item";
        check("powershell", block, 0, &[("<# one", Comment)]);
        check("powershell", block, 1, &[("two #>", Comment), ("Get-Item", Function)]);
        check("powershell", "\"a`n $x\"", 0, &[("`n", Escape), ("$x", Variable)]);
    }

    #[test]
    fn python() {
        check("python", "@app.route", 0, &[("@app.route", Attribute)]);
        let line = "def run(self): return None  # c";
        let want =
            [("def", Keyword), ("run", Function), ("self", Builtin), ("None", Constant), ("# c", Comment)];
        check("python", line, 0, &want);
        check(
            "python",
            "class Foo(Bar): x = 1_0.5e3",
            0,
            &[("Foo", Type), ("Bar", Type), ("1_0.5e3", Number)],
        );
        // A raw string has no escapes.
        check("python", r#"r"\d" + "\n""#, 0, &[(r#"r"\d""#, String), ("\\n", Escape)]);
    }

    #[test]
    fn python_triple_quotes() {
        let text = "x = \"\"\"one\n'two' \"three\"\nend\"\"\" + 1\npass";
        check("python", text, 0, &[("\"\"\"one", String)]);
        check("python", text, 1, &[("'two' \"three\"", String)]);
        check("python", text, 2, &[("end\"\"\"", String), ("1", Number)]);
        check("python", text, 3, &[("pass", Keyword)]);
    }

    #[test]
    fn json() {
        let want = [
            ("\"key\"", Property),
            ("\"v", String),
            ("\\t", Escape),
            ("\"n\"", Property),
            ("1.5", Number),
            ("true", Constant),
        ];
        check("json", r#"{"key": "v\t", "n": -1.5, "b": true}"#, 0, &want);
    }

    #[test]
    fn yaml() {
        check("yaml", "- name: web # c", 0, &[("-", Punctuation), ("name", Property), ("# c", Comment)]);
        check("yaml", "a: &anchor yes", 0, &[("&anchor", Variable), ("yes", Constant)]);
        check("yaml", "b: *anchor", 0, &[("*anchor", Variable)]);
        check("yaml", "url: http://x:80/#frag", 0, &[("url", Property)]);
        check("yaml", "'a b': !!str 1", 0, &[("'a b'", Property), ("!!str", Type), ("1", Number)]);
        assert!(!kinds("yaml", "note: don't stop").contains(&String));

        let block = "run: |\n  echo: hi\n\n  # text\nnext: 1";
        check("yaml", block, 0, &[("run", Property), ("|", Operator)]);
        check("yaml", block, 1, &[("echo: hi", String)]);
        check("yaml", block, 3, &[("# text", String)]);
        check("yaml", block, 4, &[("next", Property)]);
    }

    #[test]
    fn ansible() {
        check("ansible", "- hosts: all", 0, &[("hosts", Keyword)]);
        check("ansible", "  ansible.builtin.copy:", 0, &[("ansible.builtin.copy", Builtin)]);
        check("ansible", "  msg: \"hi {{ user }}\"", 0, &[("msg", Property), ("{{ user }}", Variable)]);
        // Words in a value are text, whatever they are called.
        assert_eq!(kinds("ansible", "- name: copy the file"), [Punctuation, Property, Punctuation]);
    }

    #[test]
    fn toml() {
        check("toml", "[a.b] # c", 0, &[("[a.b]", Section), ("# c", Comment)]);
        check("toml", "[[bin]]", 0, &[("[[bin]]", Section)]);
        check("toml", "on = 2026-12-11T10:00:00Z", 0, &[("on", Property), ("2026-12-11T10:00:00Z", Number)]);
        check("toml", "x = '''\n[no]\n''' # c", 1, &[("[no]", String)]);
        check("toml", "x = '''\n[no]\n''' # c", 2, &[("'''", String), ("# c", Comment)]);
        check("toml", "a = [\n  [1, 2],\n]", 1, &[("1", Number), ("2", Number)]);
    }

    #[test]
    fn xml() {
        let want = [("a", Tag), ("href", Attribute), ("\"x\"", String), ("&amp;", Escape), ("a", Tag)];
        check("xml", "<a href=\"x\">&amp;</a>", 0, &want);
        let text = "<!-- one\ntwo --> <b\n c='d'/> <![CDATA[ <x>\n]]> <e/>";
        check("xml", text, 0, &[("<!-- one", Comment)]);
        check("xml", text, 1, &[("two -->", Comment), ("b", Tag)]);
        check("xml", text, 2, &[("c", Attribute), ("'d'", String), ("<![CDATA[ <x>", String)]);
        check("xml", text, 3, &[("]]>", String), ("e", Tag)]);
    }

    #[test]
    fn html() {
        check("html", "<!DOCTYPE html>", 0, &[("DOCTYPE", Keyword)]);
        let want = [("img", Tag), ("width", Attribute), ("10", String), ("/a/b.png", String)];
        check("html", "<img width=10 src=/a/b.png />", 0, &want);
    }

    #[test]
    fn ini() {
        check("ini", "[main]", 0, &[("[main]", Section)]);
        check("ini", "; c = 1", 0, &[("; c = 1", Comment)]);
        let want = [("my key", Property), ("=", Operator), ("%TEMP%", Variable), ("yes", Constant)];
        check("ini", "my key = %TEMP% yes", 0, &want);
    }

    #[test]
    fn sql() {
        let want = [
            ("SELECT", Keyword),
            ("count", Builtin),
            ("f", Function),
            ("FROM", Keyword),
            ("'it''s'", String),
            ("-- c", Comment),
        ];
        check("sql", "SELECT count(*), f(x) FROM t WHERE a = 'it''s' -- c", 0, &want);
        check("sql", "declare @id INT = NULL", 0, &[("@id", Variable), ("INT", Type), ("NULL", Constant)]);
    }

    #[test]
    fn markdown() {
        check("markdown", "## Title", 0, &[("## Title", Heading)]);
        let want = [
            ("-", Punctuation),
            ("**b**", Emphasis),
            ("*c*", Emphasis),
            ("_d_", Emphasis),
            ("`e`", String),
            ("[t](u)", Link),
            ("\\*", Escape),
        ];
        check("markdown", "- a **b** *c* _d_ `e` [t](u) \\*", 0, &want);
        assert!(kinds("markdown", "snake_case_name and 2 * 3 * 4").is_empty());
        let fence = "```sh\n# not a heading\n```\n# Heading";
        check("markdown", fence, 0, &[("```", Punctuation), ("sh", Type)]);
        check("markdown", fence, 1, &[("# not a heading", String)]);
        check("markdown", fence, 3, &[("# Heading", Heading)]);
    }

    #[test]
    fn dockerfile() {
        check(
            "dockerfile",
            "FROM rust:1.95 AS b",
            0,
            &[("FROM", Keyword), ("1.95", Number), ("AS", Keyword)],
        );
        check("dockerfile", "env A=\"$B\"", 0, &[("env", Keyword), ("A", Property), ("$B", Variable)]);
        check("dockerfile", "# c", 0, &[("# c", Comment)]);
    }

    #[test]
    fn terraform() {
        check("terraform", "resource \"a\" \"b\" {", 0, &[("resource", Keyword), ("\"a\"", String)]);
        check("terraform", "  name = \"x-${var.env}\"", 0, &[("name", Property), ("${var.env}", Variable)]);
        check("terraform", "x = file(\"a\") // c", 0, &[("file", Function), ("// c", Comment)]);
    }

    #[test]
    fn nginx() {
        let want = [("location", Keyword), ("return", Keyword), ("404", Number), ("# c", Comment)];
        check("nginx", "location / { return 404; } # c", 0, &want);
        let want = [("proxy_pass", Property), ("$host", Variable), ("gzip", Property), ("on", Constant)];
        check("nginx", "  proxy_pass http://$host; gzip on;", 0, &want);
    }

    #[test]
    fn apache() {
        check("apache", "<VirtualHost *:80>", 0, &[("VirtualHost", Tag), ("80", Number), (">", Punctuation)]);
        check("apache", "</VirtualHost>", 0, &[("VirtualHost", Tag)]);
        check("apache", "  RewriteEngine On", 0, &[("RewriteEngine", Property), ("On", Constant)]);
    }

    #[test]
    fn systemd() {
        check("systemd", "[Unit]", 0, &[("[Unit]", Section)]);
        let want = [("ExecStart", Property), ("=", Operator), ("%i", Variable), ("$OPTS", Variable)];
        check("systemd", "ExecStart=/bin/x --name %i $OPTS", 0, &want);
    }

    #[test]
    fn ssh_config() {
        check("ssh_config", "Host *.example.com", 0, &[("Host", Section)]);
        check("ssh_config", "  Port 22", 0, &[("Port", Property), ("22", Number)]);
        let want = [("ControlPath", Property), ("%r", Variable), ("%h", Variable)];
        check("ssh_config", "  ControlPath ~/%r@%h", 0, &want);
        check("ssh_config", "PermitRootLogin no", 0, &[("PermitRootLogin", Property), ("no", Constant)]);
    }

    #[test]
    fn gitconfig() {
        check("gitconfig", "[remote \"origin\"]", 0, &[("[remote \"origin\"]", Section)]);
        let want = [("autocrlf", Property), ("false", Constant), ("; c", Comment)];
        check("gitconfig", "\tautocrlf = false ; c", 0, &want);
    }

    #[test]
    fn rust() {
        let want = [
            ("#[test]", Attribute),
            ("fn", Keyword),
            ("f", Function),
            ("'a", Variable),
            ("str", Type),
            ("Foo", Type),
            ("vec!", Function),
            ("'b'", String),
            ("\\n", Escape),
        ];
        check("rust", "#[test] pub fn f<'a>(x: &'a str) -> Foo { vec!['b', '\\n'] }", 0, &want);
        let nested = "/* a /* b */\nc */ let x = 1u32;";
        check("rust", nested, 1, &[("c */", Comment), ("let", Keyword), ("1u32", Number)]);
        check("rust", "let s = r#\"a \" \\n\"# ;", 0, &[("r#\"a \" \\n\"#", String), (";", Punctuation)]);
    }

    #[test]
    fn rust_raw_strings_attributes_and_deep_comments() {
        check(
            "rust",
            r###"let s = r##"a "# b"## + 1;"###,
            0,
            &[(r###"r##"a "# b"##"###, String), ("1", Number)],
        );
        let long = "let s = br###\"a\n\"## b\n\"### ; let";
        check("rust", long, 1, &[("\"## b", String)]);
        check("rust", long, 2, &[("\"### ", String), ("let", Keyword)].map(|(w, k)| (w.trim_end(), k)));
        check("rust", "let r#type = 1;", 0, &[("1", Number)]);
        let attribute = r##"#[doc = "]"] fn"##;
        check("rust", attribute, 0, &[(r##"#[doc = "]"]"##, Attribute), ("fn", Keyword)]);
        let raw = r##"#[doc = r#"]"]"#] fn"##;
        check("rust", raw, 0, &[(r##"#[doc = r#"]"]"#]"##, Attribute), ("fn", Keyword)]);
        for depth in [2, 256, 257, 1_000] {
            let closed = format!("{}\n{}let", "/*".repeat(depth), "*/".repeat(depth));
            check("rust", &closed, 1, &[("let", Keyword)]);
            let open = format!("{}\n{}let", "/*".repeat(depth), "*/".repeat(depth - 1));
            assert!(!kinds("rust", "let").is_empty());
            assert!(tokens("rust", &open)[1].iter().all(|(_, k)| *k == Comment), "{depth}");
        }
    }

    #[test]
    fn an_unclosed_template_does_not_hide_the_other_kind() {
        check("ansible", "a: {{ x {% if y %}", 0, &[("{% if y %}", Variable)]);
    }

    #[test]
    fn the_end_of_a_long_line_counts_for_the_next() {
        let text = Text::from(format!("--[[ {} ]] x\nlocal", "y".repeat(20_000)));
        let mut h = Highlighter::new(lang("lua"));
        assert_eq!(h.spans(&text, 0), [Span::new(0, 10_000, Comment)]);
        assert_eq!(h.spans(&text, 1), [Span::new(0, 5, Keyword)]);
        // One too long to read leaves things as they were.
        let text = Text::from(format!("{} --[[\nlocal", "y".repeat(200_000)));
        let mut h = Highlighter::new(lang("lua"));
        assert_eq!(h.spans(&text, 1), [Span::new(0, 5, Keyword)]);
    }

    #[test]
    fn plain_text_is_not_lexed() {
        let text = Text::from("x\n".repeat(5_000));
        let mut h = Highlighter::new(lang("plain"));
        assert!(h.spans(&text, 4_000).is_empty());
        h.edited(0, 1, 2);
        assert!(!h.pending());
        assert_eq!(h.lexed_lines(), 0);
    }

    #[test]
    fn javascript() {
        let want = [("const", Keyword), ("/a[/]b/gi", Regex), ("/", Operator), ("/", Operator)];
        check("javascript", "const re = /a[/]b/gi; a / b / c", 0, &want);
        let template = "let s = `one ${x}\ntwo` + null";
        check("javascript", template, 0, &[("`one ", String), ("${x}", Variable)]);
        check("javascript", template, 1, &[("two`", String), ("null", Constant)]);
    }

    #[test]
    fn typescript() {
        let want = [("interface", Keyword), ("Foo", Type), ("string", Type)];
        check("typescript", "interface Foo { a: string }", 0, &want);
    }

    #[test]
    fn css() {
        let want = [
            ("@media", Keyword),
            ("color", Property),
            ("#fff", Number),
            ("width", Property),
            ("12px", Number),
        ];
        check("css", "@media x { color: #fff; width: 12px }", 0, &want);
        check("css", "/* a\nb */ a { }", 1, &[("b */", Comment)]);
    }

    #[test]
    fn cisco_ios() {
        let want = [("interface", Keyword), ("GigabitEthernet0/1", Type)];
        check("cisco_ios", "interface GigabitEthernet0/1", 0, &want);
        let want = [("ip", Keyword), ("address", Keyword), ("10.0.0.1", Number), ("255.255.255.0", Number)];
        check("cisco_ios", " ip address 10.0.0.1 255.255.255.0", 0, &want);
        check(
            "cisco_ios",
            " description Link to core",
            0,
            &[("description", Keyword), ("Link to core", String)],
        );
        check("cisco_ios", "! c", 0, &[("! c", Comment)]);
    }

    #[test]
    fn routeros() {
        let want = [
            ("/ip address", Section),
            ("add", Keyword),
            ("address", Property),
            ("10.0.0.1", Number),
            ("disabled", Property),
            ("no", Constant),
        ];
        check("routeros", "/ip address add address=10.0.0.1/24 disabled=no", 0, &want);
        check("routeros", ":local x $y", 0, &[(":local", Keyword), ("$y", Variable)]);
    }

    #[test]
    fn log() {
        for (stamp, rest) in [
            ("2026-12-11T10:20:30.123Z", "ERROR x"),
            ("2026-12-11 10:20:30,123", "ERROR x"),
            ("[2026-12-11 10:20:30+02:00]", "ERROR x"),
            ("Dec  1 10:20:30", "host app: ERROR x"),
            ("10:20:30", "ERROR x"),
        ] {
            check("log", &format!("{stamp} {rest}"), 0, &[(stamp, Timestamp), ("ERROR", Error)]);
        }
        let want =
            [("WARN", Warning), ("10.0.0.1:22", Number), ("\"q\"", String), ("id", Property), ("7", Number)];
        check("log", "WARN from 10.0.0.1:22 \"q\" id=7", 0, &want);
        check("log", "DEBUG kernel panic", 0, &[("DEBUG", Info), ("panic", Error)]);
    }

    #[test]
    fn plain() {
        assert!(kinds("plain", "if \"x\" = 1 # c").is_empty());
    }

    #[test]
    fn columns_count_chars() {
        let mut out = Vec::new();
        let line = "\u{4f60}\u{597d} = \"\u{1f44d}\u{1f3fd}\" -- \u{6ce8}";
        lex_line(&lang("lua"), line, State::INITIAL, &mut out);
        assert_eq!(out, [Span::new(3, 4, Operator), Span::new(5, 9, String), Span::new(10, 14, Comment)]);
    }

    // ----- the incremental highlighter -----------------------------------------------------------------------

    #[test]
    fn opening_and_closing_a_comment_recolours_what_follows() {
        let before = Text::from("local a = 1\nlocal b = 2\nlocal c = 3\n");
        let opened = Text::from("--[[ a = 1\nlocal b = 2\nlocal c = 3\n");
        let mut h = Highlighter::new(lang("lua"));
        assert_eq!(h.spans(&before, 2)[0].kind, Keyword);
        h.edited(0, 1, 1);
        assert_eq!(h.spans(&opened, 2), [Span::new(0, 11, Comment)]);
        assert_eq!(h.spans(&opened, 1), [Span::new(0, 11, Comment)]);
        h.edited(0, 1, 1);
        assert_eq!(h.spans(&before, 2)[0].kind, Keyword);
        assert_eq!(h.spans(&before, 1)[0].kind, Keyword);
    }

    #[test]
    fn an_edit_converges_after_a_few_lines() {
        let mut text = Text::from("local x = 1 -- c\n".repeat(100_000));
        let mut h = Highlighter::new(lang("lua"));
        h.set_budget(200_000);
        h.spans(&text, 99_999);

        for (insert, new_lines) in [("y", 1), ("\n", 2)] {
            let at = text.line_start(5);
            text.insert(at, insert);
            h.edited(5, 1, new_lines);
            let before = h.lexed_lines();
            assert!(!h.spans(&text, 6).is_empty());
            assert!(!h.spans(&text, 99_999).is_empty());
            assert!(!h.pending());
            let lexed = h.lexed_lines() - before;
            assert!(lexed < 10, "{lexed} lines lexed again");
        }
    }

    #[test]
    fn work_is_bounded_and_resumes() {
        let text = Text::from(format!("--[[\n{}", "x\n".repeat(1_000)));
        let mut h = Highlighter::new(lang("lua"));
        h.set_budget(100);
        assert!(!h.advance(&text, 100), "nothing was asked for yet");
        assert!(h.spans(&text, 900).is_empty());
        assert!(h.pending());
        assert!(h.lexed_lines() <= 100);
        let mut steps = 0;
        while h.advance(&text, 100) {
            steps += 1;
            assert!(steps < 20);
        }
        assert!(!h.pending());
        assert_eq!(h.spans(&text, 900), [Span::new(0, 1, Comment)]);
    }

    #[test]
    fn long_lines_and_disabled_mode() {
        let text = Text::from("if ".repeat(100));
        let mut h = Highlighter::new(lang("lua"));
        h.set_max_line_chars(30);
        assert_eq!(h.spans(&text, 0).len(), 10);
        assert!(h.spans(&text, 0).iter().all(|s| s.end <= 30));
        h.set_disabled(true);
        assert!(h.is_disabled());
        assert!(h.spans(&text, 0).is_empty());
        h.set_disabled(false);
        assert!(!h.spans(&text, 0).is_empty());
        assert!(h.spans(&text, 99).is_empty());
        h.set_language(lang("plain"));
        assert_eq!(h.language().id, "plain");
        assert!(h.spans(&text, 0).is_empty());
    }

    /// A line that opens and closes things often.
    fn line() -> impl Strategy<Value = std::string::String> {
        let pieces = prop::sample::select(vec![
            "\"",
            "'",
            "`",
            "\"\"\"",
            "'''",
            "\\",
            "/*",
            "*/",
            "//",
            "#",
            "--",
            "--[[",
            "]]",
            "[=[",
            "]=]",
            "<!--",
            "-->",
            "<![CDATA[",
            "]]>",
            "<",
            ">",
            "</a",
            "<#",
            "#>",
            "<<EOF",
            "<<-'EOF'",
            "EOF",
            "$",
            "${",
            "}",
            "{{",
            "%",
            "@",
            "&",
            "*",
            "_",
            "**",
            "```",
            "~~~",
            "- ",
            "a: |",
            "k = ",
            "[s]",
            "/",
            "(",
            ")",
            "((",
            "0x",
            "1.",
            ".5",
            "1e+",
            " ",
            "\t",
            "word",
            "if",
            "!",
            ":",
            "\u{4f60}",
            "\u{1f44d}\u{1f3fd}",
            "e\u{301}",
            "\0",
        ]);
        let piece = prop_oneof![4 => pieces.prop_map(str::to_owned), 1 => ".{0,6}"];
        prop::collection::vec(piece, 0..14).prop_map(|v| v.concat().replace(['\n', '\r'], " "))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(300))]

        #[test]
        fn lexing_never_panics_and_spans_are_ordered(lines in prop::collection::vec(line(), 1..8)) {
            for l in LanguageRegistry::builtin().all() {
                let mut state = State::INITIAL;
                let mut out = Vec::new();
                for line in &lines {
                    state = lex_line(l, line, state, &mut out);
                    let mut at = 0;
                    for s in &out {
                        prop_assert!(s.start >= at && s.start < s.end, "{}: {:?}", l.id, out);
                        prop_assert!(s.kind != Plain);
                        at = s.end;
                    }
                    prop_assert!(at <= line.chars().count(), "{}: {:?}", l.id, out);
                }
            }
        }

        /// Whatever is edited, and however far the highlighter got in between, the result is that of a fresh run.
        #[test]
        fn incremental_equals_fresh(
            id in prop::sample::select(vec!["lua", "bash", "python", "rust", "markdown", "xml", "yaml"]),
            start in prop::collection::vec(line(), 1..12),
            edits in prop::collection::vec(
                (
                    any::<prop::sample::Index>(),
                    0usize..4,
                    prop::collection::vec(line(), 0..4),
                    any::<prop::sample::Index>(),
                    1usize..6,
                ),
                1..8,
            ),
        ) {
            let mut lines = start;
            let mut h = Highlighter::new(lang(id));
            h.spans(&Text::from(lines.join("\n")), lines.len() - 1);
            for (at, old, new, look, budget) in edits {
                let first = at.index(lines.len());
                let old = old.min(lines.len() - first);
                // A text always has a line.
                let new = if new.is_empty() && old == lines.len() { vec!["word".to_owned()] } else { new };
                h.edited(first, old, new.len());
                lines.splice(first..first + old, new);
                // Stop part of the way, so the next edit meets unfinished work.
                h.set_budget(budget);
                h.spans(&Text::from(lines.join("\n")), look.index(lines.len()));
            }
            let text = Text::from(lines.join("\n"));
            h.set_budget(1_000);
            let mut fresh = Highlighter::new(lang(id));
            for l in 0..text.len_lines() {
                prop_assert_eq!(h.spans(&text, l), fresh.spans(&text, l), "line {} of {:?}", l, lines);
            }
        }
    }
}
