# SPDX-License-Identifier: GPL-3.0-only
"""Reads winget manifests: the YAML that make.ps1, wingetcreate and winget-pkgs write, and no other. What it doesn't
know it refuses, so two files are never called the same because one was misread."""

import json
import re
from typing import Any


# Not a line's end, but one to some readers; or not to be seen by the person who reads the file.
ODD = re.compile(r"[\x00-\x09\x0b-\x1f\x7f-\x9f\u2028\u2029\ufeff]")


def word(text: str) -> str:
    """A plain, 'single' or "double" quoted value, on one line."""
    text = text.strip(" ")
    if text[:1] == "'":
        if not re.fullmatch(r"'(?:[^']|'')*'", text):
            raise ValueError(f"can't read: {text}")
        return text[1:-1].replace("''", "'")
    if text[:1] == '"':
        try:
            return json.loads(text)
        except ValueError:
            raise ValueError(f"can't read: {text}") from None
    # Anchors, tags, lists and mappings on one line, a list in a list, a comment after a value, and nothing at all.
    if (text[:1] in tuple("&*!%@`[]{}|>,#") or text in ("", "-", "?", "~", "null", "Null", "NULL") or text[:2] in ("- ", "? ", ": ")
            or " #" in text or ": " in text or text.endswith(":")):
        raise ValueError(f"can't read: {text}")
    return text


def literal(lines: list[str], at: int, indent: int, end: str) -> tuple[str, int]:
    """The text under a `|` or `|-`, whose key stands at `indent`, as it is: a # or an empty line is part of it."""
    first = next((n for n in range(at, len(lines)) if lines[n].strip(" ")), len(lines))
    deep = len(lines[first]) - len(lines[first].lstrip(" ")) if first < len(lines) else 0
    if deep <= indent or any(len(line) > deep for line in lines[at:first]):
        raise ValueError(f"can't read the text at line {at}")
    said = []
    while at < len(lines) and (not lines[at].strip(" ") or lines[at].startswith(" " * deep)):
        said.append(lines[at][deep:])
        at += 1
    return "\n".join(said).rstrip("\n") + ("" if end else "\n"), at


def read(text: str) -> Any:
    """Mappings, lists and words, each as text, and the text after a `|`; one inside another by two spaces."""
    text = text.removeprefix("\ufeff").replace("\r\n", "\n")
    if odd := ODD.search(text):
        raise ValueError(f"can't read the character {odd[0]!r}")
    lines = text.split("\n")

    def next_from(at: int) -> int:
        """The next line that says something. A comment is only one here: in a literal text it is part of it."""
        while at < len(lines) and (not lines[at].strip(" ") or lines[at].lstrip(" ").startswith("#")):
            at += 1
        return at

    def look(at: int) -> tuple[int, str]:
        """How deep a line is, and what it says; -1 after the last one."""
        return (len(lines[at]) - len(lines[at].lstrip(" ")), lines[at].strip(" ")) if at < len(lines) else (-1, "")

    def block(at: int, indent: int) -> tuple[Any, int]:
        if look(at)[1].startswith("- "):
            items = []
            while look(at)[0] == indent and look(at)[1].startswith("- "):
                rest = look(at)[1][2:]
                if re.match(r"\w+:( |$)", rest):
                    # The first key of a mapping stands beside the dash.
                    lines[at] = " " * (indent + 2) + rest
                    item, at = block(at, indent + 2)
                else:
                    item, at = word(rest), next_from(at + 1)
                items.append(item)
            return items, at
        found: dict[str, Any] = {}
        while look(at)[0] == indent and not look(at)[1].startswith("- "):
            key = re.match(r"(\w+):(?: +(.*))?$", look(at)[1])
            if not key or key[1] in found:
                raise ValueError(f"can't read, or there twice: {look(at)[1]}")
            # Not `|+`, which also keeps the empty lines at the end, nor a text in a file whose last line has no end:
            # nobody writes them here, and what they say hangs on what can't be seen.
            if (start := re.fullmatch(r"\|(-?)", key[2] or "")) and lines[-1] == "":
                found[key[1]], at = literal(lines, at + 1, indent, start[1])
                at = next_from(at)
                continue
            at = next_from(at + 1)
            if key[2]:
                found[key[1]] = word(key[2])
            else:
                deep, said = look(at)
                if not (deep > indent or deep == indent and said.startswith("- ")):
                    raise ValueError(f"nothing under {key[1]}")
                found[key[1]], at = block(at, deep)
        return found, at

    start = next_from(0)
    if start == len(lines):
        raise ValueError("nothing in it")
    whole, end = block(start, look(start)[0])
    if end != len(lines):
        raise ValueError(f"can't read: {look(end)[1]}")
    return whole
