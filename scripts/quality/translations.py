#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Checks the translation files for what the Rust tests (crates/*/tests/i18n.rs) leave out: files gettext can't
read, entries written twice, plural forms the language's header doesn't ask for, and placeholders that differ in
any entry, wrapped and plural ones included.

    python3 scripts/quality/translations.py        needs gettext's msgfmt and msgcat
"""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TEMPLATES = ("i18n/shellglow-ui.pot", "crates/shellglow-editor-ui/i18n/shellglow-editor-ui.pot")
# As Slint reads them: {{ and }} are the characters themselves; {} and {0} take a value, {n} the count.
HOLE = re.compile(r"\{\{|\}\}|\{[^{}]*\}")
FIELD = re.compile(r'^(msgctxt|msgid_plural|msgid|msgstr(?:\[\d+\])?) "(.*)"$')


def holes(text: str) -> list[str]:
    return sorted("{}" if h[1:-1].isdigit() else h for h in HOLE.findall(text) if h not in ("{{", "}}"))


def entries(text: str) -> list[dict[str, str]]:
    """Each entry of a file msgcat wrote with --no-wrap: one line for each field."""
    out = []
    for block in text.split("\n\n"):
        fields = dict(m.groups() for line in block.splitlines() if (m := FIELD.match(line)))
        if fields.get("msgid"):
            out.append(fields)
    return out


def problems(entry: dict[str, str], plurals: int) -> list[str]:
    said = entry["msgid"]
    out = []
    if "msgid_plural" in entry:
        forms = [entry.get(f"msgstr[{i}]", "") for i in range(plurals)]
        if f"msgstr[{plurals}]" in entry:
            out.append(f"more than the language's {plurals} plural forms")
        if not all(forms):
            out.append(f"needs {plurals} plural forms")
        wanted = [holes(said), holes(entry["msgid_plural"])]
        for form in filter(None, forms):
            # A form for exactly one may leave the count out.
            if holes(form) not in wanted:
                out.append(f"placeholders {holes(form)} in {form!r}, {wanted[-1]} in the English")
    elif holes(entry.get("msgstr", "")) != holes(said):
        out.append(f"placeholders {holes(entry.get('msgstr', ''))} in {entry.get('msgstr', '')!r}, "
                   f"{holes(said)} in the English")
    return out


def main() -> int:
    bad = 0

    def fail(path: Path, what: str) -> None:
        nonlocal bad
        bad += 1
        print(f"::error file={path.relative_to(ROOT).as_posix()},title=Translations::{what}")

    checked = 0
    for template in TEMPLATES:
        pot = ROOT / template
        files = sorted(pot.parent.glob(f"*/LC_MESSAGES/{pot.stem}.po"))
        if not files:
            fail(pot, "no translation found")
        for path in files:
            # Also refuses an entry written twice.
            read = subprocess.run(["msgfmt", "--check-header", "--check-domain", "-o", "/dev/null", str(path)],
                                  stderr=subprocess.PIPE, encoding="utf-8")
            if read.returncode:
                fail(path, read.stderr.strip().replace("\n", "%0A"))
                continue
            text = subprocess.run(["msgcat", "--no-wrap", str(path)], check=True, stdout=subprocess.PIPE,
                                  encoding="utf-8").stdout
            count = re.search(r"nplurals=(\d+)", text)
            if not count:
                fail(path, "no Plural-Forms in the header")
                continue
            for entry in entries(text):
                checked += 1
                for what in problems(entry, int(count.group(1))):
                    fail(path, f"{entry['msgid']!r}: {what}")
    if not bad:
        print(f"{checked} translations agree with the English")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
