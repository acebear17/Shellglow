# SPDX-License-Identifier: GPL-3.0-only
"""Reads winget manifests: the YAML that make.ps1, wingetcreate and winget-pkgs write, and no other. What it doesn't
know it refuses, so two files are never called the same because one was misread."""

import json
import re
from typing import Any


def word(text: str) -> str:
    """A plain, 'single' or "double" quoted value, on one line."""
    text = text.strip()
    if text[:1] == "'":
        if not re.fullmatch(r"'(?:[^']|'')*'", text):
            raise ValueError(f"can't read: {text}")
        return text[1:-1].replace("''", "'")
    if text[:1] == '"':
        try:
            return json.loads(text)
        except ValueError:
            raise ValueError(f"can't read: {text}") from None
    # Anchors, tags, lists and mappings on one line, and a comment after a value.
    if text[:1] in tuple("&*!%@`[]{}|>") or " #" in text or ": " in text or text.endswith(":"):
        raise ValueError(f"can't read: {text}")
    return text


def read(text: str) -> Any:
    """Mappings, lists and words, each as text, and the text after a `|-`; one inside another by two spaces."""
    lines = [(len(line) - len(line.lstrip(" ")), line.strip()) for line in text.removeprefix("\ufeff").splitlines()
             if line.strip() and not line.lstrip().startswith("#")]
    if not lines:
        raise ValueError("nothing in it")

    def block(at: int, indent: int) -> tuple[Any, int]:
        if lines[at][1].startswith("- "):
            items = []
            while at < len(lines) and lines[at][0] == indent and lines[at][1].startswith("- "):
                rest = lines[at][1][2:]
                if re.match(r"\w+:( |$)", rest):
                    # The first key of a mapping stands beside the dash.
                    lines[at] = (indent + 2, rest)
                    item, at = block(at, indent + 2)
                else:
                    item, at = word(rest), at + 1
                items.append(item)
            return items, at
        found: dict[str, Any] = {}
        while at < len(lines) and lines[at][0] == indent and not lines[at][1].startswith("- "):
            key = re.match(r"(\w+):(?: +(.*))?$", lines[at][1])
            if not key or key[1] in found:
                raise ValueError(f"can't read, or there twice: {lines[at][1]}")
            at += 1
            if re.fullmatch(r"[|>][-+]?", key[2] or ""):
                said = []
                while at < len(lines) and lines[at][0] > indent:
                    said.append(lines[at][1])
                    at += 1
                found[key[1]] = "\n".join(said)
            elif key[2]:
                found[key[1]] = word(key[2])
            else:
                if at == len(lines) or not (lines[at][0] > indent or lines[at][0] == indent and lines[at][1].startswith("- ")):
                    raise ValueError(f"nothing under {key[1]}")
                found[key[1]], at = block(at, lines[at][0])
        return found, at

    whole, end = block(0, lines[0][0])
    if end != len(lines):
        raise ValueError(f"can't read: {lines[end][1]}")
    return whole
