#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Checks that what the documentation points to is there. Builds nothing.

    python3 scripts/quality/docs.py

    link      a link that stays in the repository: its file, and the heading after its `#`
    path      a file or folder named by its path, from one of the folders at the top: in a document as `code` or in
              a block of commands, a document in a comment of the code, a script or setting in a workflow or script
    command   the crate, test, program or example a cargo command names
    adr       the ADR index against the ADRs, and every ADR a document or the code names
    list      each workflow has its row in docs/dev/ci.md, each crate its own in AGENTS.md and CONTRIBUTING.md,
              and packaging/macos has the same languages as the manual (crates/shellglow-ui/src/help.rs)

    exit 0   all of it is there
    exit 1   something isn't
    exit 2   nothing could be checked

It can't tell whether the words are true: that stays with whoever reviews them. A file named without its folder
isn't looked for, as it may be one of the reader's. Links to other sites aren't tried, as another site's bad day
must not fail a pull request. The manual (crates/shellglow-ui/help) has a format and tests of its own, in help.rs.
What is wrong but has to stay goes in ACCEPTED with the reason.
"""

import json
import re
import subprocess
import sys
import tomllib
from collections import Counter
from pathlib import Path
from typing import Iterator, NamedTuple
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parents[2]
INDEX = "docs/adr/table-of-contents.md"
HELP_RS = "crates/shellglow-ui/src/help.rs"
MACOS_CHECK = "packaging/macos/check.sh"

# (file, what it names) -> why it stays. `<language>` stands for one part of a name, as it does in a document.
ACCEPTED: dict[tuple[str, str], str] = {
    ("CONTRIBUTING.md", "i18n/<language>/LC_MESSAGES/shellglow-ui.po"): "the example of a language to add",
    ("CONTRIBUTING.md", "crates/shellglow-ui/help/<language>/"): "the example of a language to add",
    ("CONTRIBUTING.md", "packaging/macos/<language>.lproj/InfoPlist.strings"): "the example of a language to add",
    ("benches/renderer/README.md", "docs/benchmarks/renderer-skia-<id>.md"): "written by the evaluation it describes",
    ("benches/renderer/README.md", "docs/benchmarks/renderer-skia.md"): "written by the evaluation it describes",
    ("crates/shellglow-ui/tests/renderer.rs", "docs/benchmarks/renderer-skia.md"): "written by that evaluation",
    ("crates/shellglow-ui/tests/renderer.rs", "docs/benchmarks/renderer-skia-<machine>.md"): "written by that evaluation",
}

MANUAL = "crates/shellglow-ui/help/"
# Records of what was decided or found at the time. A file they name may since have moved; their links may not break.
RECORDS = re.compile(r"docs/adr/\d|docs/audit-")
# The folders it names are the app's own, on the person's computer.
OF_THE_APP = "PRIVACY.md"
# Made-up names, for the scripts' own tests.
MADE_UP = re.compile(r"scripts/(?:.*/)?test[_-][^/]*$")
# Which names count in which files. A workflow or a script also names what it makes, so only what it runs or reads.
READ = (".sh", ".ps1", ".py", ".toml", ".rs")
NAMED = {".md": "", ".yml": READ, ".sh": READ, ".ps1": READ, ".py": READ, ".rs": ".md", ".slint": ".md", ".toml": ".md"}
# In code only the comments speak of this repository: the app and its tests are about other people's files.
COMMENT = {".rs": re.compile(r"//.*"), ".slint": re.compile(r"//.*"), ".toml": re.compile(r"#.*")}
# So are the examples in other languages. Commands are in these, or in a block that names none.
COMMANDS = {"", "sh", "bash", "shell", "console", "powershell", "pwsh", "text", "yaml", "yml"}
# This can be a branch, named after the kind of change: docs/fix-links. A folder is written with a `/` at its end.
# And the app has a folder scripts/ too, with a person's Lua scripts and its own lists of them.
OTHERS = re.compile(r"docs/[\w-]+|scripts/.*\.(?:lua|jsonl?)")

FENCE = re.compile(r"^\s*(?:(?:>|[-*+]|\d+[.)])\s*)*(`{3,}(?!.*`)|~{3,})\s*([\w-]*)")
CODE = re.compile(r"(`+)(.+?)\1")
# Of one line: parts() follows a comment into the next. re.S changes nothing there, but code scanning asks for it.
CODE_OR_COMMENT = re.compile(r"(`+)(.+?)\1|<!--.*?(?:-->|$)", re.S)
LINK = re.compile(r"\]\(\s*<?([^()\s<>]+(?:\([^()\s]*\)[^()\s<>]*)?)>?(?:\s+[\"'(][^)]*)?\)")
REFERENCE = re.compile(r"^ {0,3}\[(?!\^)[^\]]+\]:\s+<?([^\s>]+)")
HTML_LINK = re.compile(r"\b(?:src|srcset|href)=[\"']([^\"'\s]+)")
HTML_ID = re.compile(r"<\w+[^>]*\b(?:id|name)=[\"']([^\"']+)")
HEADING = re.compile(r"^ {0,3}#{1,6}\s+(.+?)\s*#*$")
RULE = re.compile(r" *([-*_])(?: *\1){2,} *$")
# A list's item with the spaces before its words, or a footnote, which goes on as an item does.
ITEM = re.compile(r" *(?:(?:[-*+]|\d+[.)])(?: {1,4}(?! )| |$)|(\[\^[^\]]+\]:))")
UNDERLINE = re.compile(r"^ {0,3}(?:=+|-+)\s*$")
# A line of a file as it is written, which GitHub shows with `?plain=1`.
PLAIN_LINE = re.compile(r"L\d+(?:C\d+)?(?:-L\d+(?:C\d+)?)?")
# With the 0 they all start with, as a year or a number of bytes can follow: ADR 0004, 2026-12-11.
ADR = re.compile(r"\bADRs? (0\d{3}(?:(?:, and |, | and | or | to |–)0\d{3}\b)*)\b")


class Problem(NamedTuple):
    rule: str
    file: str
    line: int
    what: str
    why: str


class Files:
    """The repository's files by name, as git spells them: a wrong capital is found on every system."""

    def __init__(self, names: list[str]):
        self.names = sorted(names)
        self.known = set(self.names) | {"/".join(n.split("/")[:i]) for n in names for i in range(1, n.count("/") + 1)}
        self.top = sorted({n.split("/")[0] for n in names if "/" in n})
        self.lines = "\n".join("/" + n for n in self.names)

    def matches(self, named: str) -> bool:
        """Whether a file or folder has this name, from the root or from any folder: a page about one crate says
        `tests/i18n.rs`. `<language>`, `{language}` and `…` stand for one part of a name, `*` for any number of them
        (as git reads it), and `{a,b}` for either."""
        pattern = ""
        for part in re.split(r"(\*+|<[^>]*>|…|\.\.\.|\{[^}]*\})", named.rstrip("/")):
            if part.startswith("*"):
                pattern += ".*"
            elif "," in part and part.startswith("{"):
                pattern += "(?:" + "|".join(map(re.escape, part[1:-1].split(","))) + ")"
            elif part in ("…", "...") or part.startswith(("<", "{")):
                pattern += "[^/\n]*"
            else:
                pattern += re.escape(part)
        return re.search(f"/{pattern}(?:/|$)", self.lines, re.M) is not None


def parts(text: str) -> tuple[list[str], list[str]]:
    """The lines of a Markdown file twice: its words, and its commands and other code. What belongs to the other is
    blank, and in both what is in a comment or in an example of another language."""
    words, code = [], []
    fence, language, quoted, comment = "", "", False, False
    # Four spaces make a block of code, but not right below a paragraph: there they go on with it. In a list they
    # count from where the words of the item start: `items` has that for each list the line is in.
    items, paragraph = [0], False
    for line in text.splitlines():
        flat = line.expandtabs(4)
        indent = len(flat) - len(flat.lstrip())
        # A block of code ends with the quote or the item it is in, closed or not.
        if fence and (quoted and not flat.lstrip().startswith(">") or flat.strip() and indent < items[-1]):
            fence = ""
        if fence:
            mark = FENCE.match(line)
            # In a block that isn't quoted, `> ```` is one of its lines.
            if (mark and mark[1].startswith(fence) and not line[mark.end(1):].strip() and indent < items[-1] + 4
                    and (quoted or line.lstrip().startswith(fence))):
                fence, line = "", ""
            words.append("")
            code.append(line if language in COMMANDS else "")
            continue
        if not comment and flat.strip():
            rule = RULE.match(flat)
            if not paragraph or rule or FENCE.match(line) or ITEM.match(flat) or HEADING.match(line):
                while indent < items[-1]:
                    items.pop()
            if indent >= items[-1] + 4 and not paragraph:
                words.append("")
                code.append(line)
                continue
            at = 0
            while not rule and indent < items[-1] + 4 and (item := ITEM.match(flat, at)):
                items.append(indent + 4 if item[1] else item.end())
                at = item.end()
                indent = at + len(flat[at:]) - len(flat[at:].lstrip())
            if (mark := FENCE.match(line)) and indent < items[-1] + 4:
                fence, language, quoted, paragraph = mark[1], mark[2].lower(), flat.lstrip().startswith(">"), False
                words.append("")
                code.append("")
                continue
        paragraph = bool(line.strip()) and not HEADING.match(line) and not RULE.match(flat)
        if comment:
            _, end, line = line.partition("-->")
            comment = not end
        # Whichever starts first holds the other.
        found = list(CODE_OR_COMMENT.finditer(line))
        comment = comment or bool(found) and not found[-1][2] and not found[-1][0].endswith("-->")
        words.append(CODE_OR_COMMENT.sub(lambda m: " " * len(m[0]), line))
        # Two pieces of code are two commands.
        code.append(" ; ".join(m[2] for m in found if m[2]))
    return words, code


def anchor(heading: str) -> str:
    """GitHub's name for a heading: its words as shown, small, with `-` for a space and no other signs."""
    shown = re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", heading)
    # What looks like a tag or like emphasis inside `code` is part of the words.
    shown = re.sub(r"(`+)(.+?)\1|<[^>]+>|(?<!\w)__?(?=\S)([^`]+?)__?(?!\w)", lambda m: m[2] or m[3] or "", shown)
    return re.sub(r"[^\w\- ]", "", shown.lower()).replace(" ", "-")


def anchors(text: str) -> set[str]:
    """What can follow a `#`: GitHub's name for each heading, and the ids written in HTML."""
    words, lines = parts(text)[0], text.splitlines()
    found, seen = set(), Counter()
    for shown, raw, under in zip(words, lines, [*words[1:], ""]):
        found.update(HTML_ID.findall(shown))
        title = HEADING.match(raw) if HEADING.match(shown) else None
        if title or shown.strip() and UNDERLINE.match(under):
            name = own = anchor(title[1] if title else raw.strip())
            while name in seen:
                seen[own] += 1
                name = f"{own}-{seen[own]}"
            seen[name] = 0
            found.add(name)
    return found


def resolve(file: str, target: str) -> str | None:
    """The path from the root of what `file` links to, or None when it is outside the repository."""
    at = [] if target.startswith("/") else file.split("/")[:-1]
    for part in target.strip("/").split("/"):
        if part == "..":
            if not at:
                return None
            at.pop()
        elif part not in ("", "."):
            at.append(part)
    return "/".join(at)


def check_links(files: Files, texts: dict[str, str], repository: str) -> Iterator[Problem]:
    own = re.compile(re.escape(repository) + r"/(?:blob|tree|raw)/main/|https://raw\.githubusercontent\.com/"
                     + re.escape(repository.removeprefix("https://github.com/")) + "/main/", re.I)
    known: dict[str, set[str]] = {}
    for file, text in texts.items():
        if not file.endswith(".md") or file.startswith(MANUAL):
            continue
        for number, line in enumerate(parts(text)[0], 1):
            for target in LINK.findall(line) + REFERENCE.findall(line) + HTML_LINK.findall(line):
                # This repository's own files under their full address, as a package's page needs them.
                target = own.sub("/", target)
                if re.match(r"[a-z][a-z0-9+.-]*:|//", target, re.I):
                    continue
                # Taken apart before it is decoded: `%23` is a `#` in a name.
                path, _, anchor = target.partition("#")
                path, _, query = path.partition("?")
                path, anchor = unquote(path), unquote(anchor)
                path = resolve(file, path) if path else file
                if path is None or (path and path not in files.known):
                    yield Problem("link", file, number, target, "there is no such file or folder in the repository")
                elif query == "plain=1" and PLAIN_LINE.fullmatch(anchor):
                    continue
                elif anchor and path.endswith(".md") and path in texts:
                    if path not in known:
                        known[path] = anchors(texts[path])
                    if anchor not in known[path] | {"top"}:
                        yield Problem("link", file, number, target, f"{path} has no heading with that name")


def code_lines(file: str, text: str) -> list[str]:
    if file.endswith(".md"):
        return parts(text)[1]
    comment = COMMENT.get(Path(file).suffix)
    return [m[0] if (m := comment.search(line)) else "" for line in text.splitlines()] if comment else text.splitlines()


def check_paths(files: Files, texts: dict[str, str]) -> Iterator[Problem]:
    named = re.compile(r"(?<![\w./$}\\-])(?:\./)?((?:" + "|".join(map(re.escape, files.top))
                       + r")/(?:[\w.*/@+…-]|<[^<>\s]*>|\{[\w.,*-]*\})*)")
    for file, text in texts.items():
        ending = NAMED.get(Path(file).suffix)
        if ending is None or file == OF_THE_APP or file.startswith(MANUAL) or RECORDS.match(file) or MADE_UP.match(file):
            continue
        for number, line in enumerate(code_lines(file, text), 1):
            for path in named.findall(line):
                path = path.rstrip(".")
                if path.endswith(ending) and not OTHERS.fullmatch(path) and not files.matches(path):
                    yield Problem("path", file, number, path, "there is no such file or folder in the repository")


def check_commands(targets: dict[str, dict[str, set[str]]], others: set[str], texts: dict[str, str]) -> Iterator[Problem]:
    """`targets` has the crates that have each test, program and example, and each crate itself; `others` the names of
    the packages they are built from, which `cargo update -p` and `cargo tree -p` also take."""
    flags = {"-p": "package", "--package": "package", "--test": "test", "--bin": "bin", "--example": "example"}
    flag = re.compile(r"(?<!\S)(" + "|".join(flags) + r")[ =]([A-Za-z][\w-]*)(?![\w-]*[@$*</])")
    for file, text in texts.items():
        if not file.endswith((".md", ".yml", ".sh", ".ps1")) or RECORDS.match(file):
            continue
        joined, start = "", 0
        for number, line in enumerate(code_lines(file, text), 1):
            start = start if joined else number
            joined += line
            if re.search(r"[\\`]$", joined):  # goes on in the next line, in sh and in PowerShell
                joined = joined[:-1]
                continue
            for command in re.split(r"&&|\|\||[;|]", joined):
                _, cargo, arguments = command.partition("cargo ")
                # Those name a program from elsewhere, or a new one. What follows ` -- ` is the program's own.
                if not cargo or re.match(r"(?:\+\S+ )?(?:binstall|init|install|new|uninstall) ", arguments):
                    continue
                names = [(name, flags[name], value) for name, value in flag.findall(arguments.partition(" -- ")[0])]
                crates = {value for _, kind, value in names if kind == "package"} & targets["package"].keys()
                for name, kind, value in names:
                    owners = targets[kind].get(value, set())
                    if not owners and not (kind == "package" and value in others):
                        yield Problem("command", file, start, f"{name} {value}", f"the workspace has no such {kind}")
                    elif owners and crates and not owners & crates:
                        yield Problem("command", file, start, f"{name} {value}",
                                      f"this {kind} is in {', '.join(sorted(owners))}, not in {', '.join(sorted(crates))}")
            joined = ""


def check_adrs(texts: dict[str, str]) -> Iterator[Problem]:
    listed: dict[str, int] = {}
    records = {f: t for f, t in texts.items() if re.match(r"docs/adr/\d{4}-[^/]*\.md$", f)}
    row = re.compile(r"^\| \[(\d{4})\]\(([^)]+)\) \| (.+?) \| (.+?) \|$")
    for number, line in enumerate(texts.get(INDEX, "").splitlines(), 1):
        if not (m := row.match(line)):
            continue
        adr, name, title, status = m.groups()
        file = f"docs/adr/{name}"
        if adr in listed:
            yield Problem("adr", INDEX, number, adr, f"already listed in line {listed[adr]}")
        listed[adr] = number
        if file not in records:
            yield Problem("adr", INDEX, number, name, "there is no such ADR")
            continue
        text = records[file]
        heading = re.search(r"^# ADR (\d{4}) — (.+)$", text, re.M)
        if not name.startswith(adr) or not heading or heading.groups() != (adr, title):
            yield Problem("adr", INDEX, number, adr, f"{file} has the title {heading and heading[2]!r}, not {title!r}")
        said = re.search(r"^- \*\*Status:\*\* (.+)$", text, re.M)
        plain = re.sub(r"\[(?:ADR )?([^\]]*)\]\([^)]*\)|ADR ", r"\1", said[1]) if said else "nothing"
        if not re.match(re.escape(status) + r"(?!\w)", plain):
            yield Problem("adr", INDEX, number, adr, f"its status here is {status!r}, in {file} {plain!r}")
    numbers = Counter(f[9:13] for f in records)
    for file in records:
        if file[9:13] not in listed:
            yield Problem("adr", file, 1, file[9:13], f"not listed in {INDEX}")
        if numbers[file[9:13]] > 1:
            yield Problem("adr", file, 1, file[9:13], "two ADRs have this number")
    for file, text in texts.items():
        if MADE_UP.match(file):
            continue
        for number, line in enumerate(text.splitlines(), 1):
            for adr in re.findall(r"\d{4}", " ".join(ADR.findall(line))):
                if adr not in numbers:
                    yield Problem("adr", file, number, f"ADR {adr}", "there is no such ADR")


def check_lists(files: Files, texts: dict[str, str], crates: set[str]) -> Iterator[Problem]:
    page = "docs/dev/ci.md"
    for name in files.names:
        if (m := re.fullmatch(r"\.github/workflows/([^/]+\.ya?ml)", name)) and f"\n| `{m[1]}` |" not in "\n" + texts.get(page, ""):
            yield Problem("list", page, 1, m[1], "this workflow has no row in the table of workflows")
    for page in ("AGENTS.md", "CONTRIBUTING.md"):
        listed = "\n".join(line for line in texts.get(page, "").splitlines() if line.startswith("|"))
        for crate in sorted(crates):
            if f"`{crate}`" not in listed:
                yield Problem("list", page, 1, crate, "this crate isn't in the table of crates")


def check_macos_languages(files: Files, texts: dict[str, str]) -> Iterator[Problem]:
    """The languages packaged for macOS (packaging/macos/*.lproj and check.sh) match the manual's LANGUAGES plus en."""
    has_macos = any(n.startswith("packaging/macos/") for n in files.names)
    if HELP_RS not in texts and MACOS_CHECK not in texts and not has_macos:
        return
    help_text = texts.get(HELP_RS, "")
    match = re.search(r"const\s+LANGUAGES\b[^=]*=\s*&?\[([^\]]*)\]", help_text, re.S)
    if not match:
        yield Problem("list", HELP_RS, 1, "LANGUAGES", "couldn't read the list of manual languages")
        return
    expected = {"en"} | {lang.replace("_", "-") for lang in re.findall(r'"([^"]+)"', match[1])}
    lproj_dirs = {m[1] for n in files.names if (m := re.match(r"packaging/macos/([^/]+)\.lproj/", n))}
    lproj_strings = {m[1] for n in files.names if (m := re.fullmatch(r"packaging/macos/([^/]+)\.lproj/InfoPlist\.strings", n))}
    for lang in sorted(expected - lproj_strings):
        yield Problem("list", "packaging/macos", 1, f"{lang}.lproj/InfoPlist.strings",
                      "this language is in the manual, not in packaging/macos")
    for lang in sorted(lproj_dirs - expected):
        yield Problem("list", f"packaging/macos/{lang}.lproj", 1, f"{lang}.lproj",
                      "this language isn't in the manual")
    check_text = texts.get(MACOS_CHECK)
    if check_text is None:
        yield Problem("list", MACOS_CHECK, 1, MACOS_CHECK, "the macOS check script is missing")
        return
    checked: set[str] | None = None
    line_no = 1
    for number, line in enumerate(check_text.splitlines(), 1):
        if m := re.match(r"^\s*for\s+language\s+in\s+([^;]+);\s*do\b", line):
            checked = set(m[1].split())
            line_no = number
            break
    if checked is None:
        yield Problem("list", MACOS_CHECK, 1, "for language in ...",
                      "couldn't find the list of macOS languages in check.sh")
        return
    for lang in sorted(expected - checked):
        yield Problem("list", MACOS_CHECK, line_no, lang, "this language is in the manual, not checked by check.sh")
    for lang in sorted(checked - expected):
        yield Problem("list", MACOS_CHECK, line_no, lang, "this language is checked by check.sh, not in the manual")


def report(problems: list[Problem], accepted: dict[tuple[str, str], str]) -> int:
    named = {key: re.compile(re.sub(r"<[^>]*>", "[^/]+", re.escape(key[1]))) for key in accepted}
    new, used = [], set()
    for p in problems:
        key = next((k for k in accepted if k[0] == p.file and named[k].fullmatch(p.what)), None)
        if key is None:
            new.append(p)
            continue
        used.add(key)
        print(f"accepted: {p.file}:{p.line}: {p.what}: {accepted[key]}")
    for file, what in sorted(accepted.keys() - used):
        print(f"::warning file={file},title=Documentation::{what} is right again: remove it from ACCEPTED in "
              "scripts/quality/docs.py")
    for p in new:
        print(f"{p.rule}: {p.file}:{p.line}: {p.what}: {p.why}")
        print(f"::error file={p.file},line={p.line},title=Documentation: {p.rule}::{p.what}: {p.why}")
    return len(new)


def check() -> int:
    run = lambda *a: subprocess.run(a, cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout
    # Also what is new and not yet added, so that it can be run before a commit.
    names = run("git", "ls-files", "-z", "--cached", "--others", "--exclude-standard").split("\0")
    files = Files([n for n in dict.fromkeys(names) if n and (ROOT / n).is_file()])
    texts = {n: (ROOT / n).read_text("utf-8", "replace") for n in files.names if Path(n).suffix in NAMED}
    packages = json.loads(run("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"))["packages"]
    targets: dict[str, dict[str, set[str]]] = {k: {} for k in ("package", "test", "bin", "example")}
    for package in packages:
        targets["package"][package["name"]] = {package["name"]}
        for target in package["targets"]:
            targets.setdefault(target["kind"][0], {}).setdefault(target["name"], set()).add(package["name"])
    if not packages or not packages[0]["repository"]:
        raise ValueError("no crate says where the repository is")
    others = {p["name"] for p in tomllib.loads((ROOT / "Cargo.lock").read_text("utf-8")).get("package", [])}
    problems = [
        *check_links(files, texts, packages[0]["repository"]), *check_paths(files, texts),
        *check_commands(targets, others, texts), *check_adrs(texts), *check_lists(files, texts, set(targets["package"])),
        *check_macos_languages(files, texts),
    ]
    if bad := report(sorted(set(problems), key=lambda p: (p.file, p.line, p.what)), ACCEPTED):
        print(f"{bad} thing(s) the documentation names aren't there")
        return 1
    print(f"what {sum(n.endswith('.md') and not n.startswith(MANUAL) for n in texts)} documents point to is there")
    return 0


def main() -> int:
    if len(sys.argv) > 1:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        return check()
    except (OSError, subprocess.CalledProcessError, ValueError) as e:
        print(f"::error title=Documentation::nothing could be checked: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    # Into a file or a pipe, Windows would use the system's own encoding, which can't write every sign.
    sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main())
