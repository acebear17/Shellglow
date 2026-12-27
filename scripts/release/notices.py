#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""The notices of what others wrote and Shellglow's packages hold: makes THIRD-PARTY-NOTICES.txt, or checks it.

    python3 scripts/release/notices.py            writes the file
    python3 scripts/release/notices.py --check    stops when the file isn't what this writes

Run it when the version, a dependency, one of its features or packaging/notices changes, and commit the file: every
package takes it from the repository. Nothing is compiled; cargo downloads the crates it hasn't got.

`cargo tree` says which crates are compiled into the programs, and with which features, for each target in deny.toml.
Their archives are read, if they are the ones Cargo.lock names: files with a licence or with the names of others, and what
has a copyright line in any other text. packaging/notices/parts.toml has what the archives don't say: texts some crates
leave out, parts that aren't crates, and what source code says about where it is from. Its own comments say how to write an
entry.

It stops when the text of a licence is missing that a crate's manifest, a file of a crate or a part in parts.toml names;
when a crate carries something that parts.toml doesn't know: C, a picture, a font, or a file that isn't text; when a file
isn't text that has the name of source code (SOURCE), a page (PAGE) or a licence (LICENCE, without CODE); when a text of a
crate names another licence that parts.toml doesn't know, with a copyright line beside it or without one; when a feature is
on that parts.toml says adds code from elsewhere, until it says too where the notices of that are; when an entry is for
something that isn't used any more, or that the build doesn't choose any more; and when it quotes a sentence, but neither to
its full stop nor to the end of its paragraph. A file that only points to a licence isn't its text, and no text counts for a
licence KNOWN has no words of. It judges no licence: which are allowed is for deny.toml to say.

It passes over some files of a crate without a word: the settings of cargo and of other tools (SETTINGS), and what is in a
folder for tests, benchmarks, examples or documentation (ASIDE). In READMEs and other pages it looks for copyright and SPDX
lines, but doesn't ask about other licences they name: they compare them. The source code and other texts of a tool of the
build it looks through only in the folders that parts.toml says go into the programs. The licence files of the tool are read
all the same, and stop it when they aren't texts; so does what the tool carries and parts.toml doesn't know.

Of source code it reads the SPDX-License-Identifier lines, wherever they stand, and the comments that start a line: with //
or /*, or with #, ; or -- and a blank; and those in <!-- --> and <copyright>. It is no full reader of every language and every
kind of page. What stands in another place can pass without a word: among others a comment after code or a form feed on its
line, what follows the first */ of a nested one, a comment that another language starts in another way, such as @ in ARM's
assembly or --[[ in Lua, and text that isn't in a comment, such as strings or the <desc> of an SVG.

A quote that ends too early can pass without a word too, among others:
- at a ".", "!" or "?" that isn't the sentence's, as in an abbreviation or in vec!;
- where a paragraph ends: at a line without a word, at one that starts with TODO, FIXME or XXX, and at one that starts with
  //, /// or //! when the line before doesn't start with the same;
- where the sentence goes on in another comment: in a second /* */ or <!-- -->, or in // before or behind a /* */;
- where it goes on in the next line, in source code outside of the comments the script reads.

It can't find what nobody has written down. When a crate is new, or a version of it, look yourself for code from
elsewhere, also behind the features that aren't on.
"""

import argparse
import hashlib
import io
import json
import re
import subprocess
import sys
import tarfile
import textwrap
import tomllib
from collections import Counter
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from functools import cache
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FILE = "THIRD-PARTY-NOTICES.txt"
LIST = "packaging/notices/parts.toml"
KEPT = "packaging/notices/texts"
FONTS = "assets/fonts"
COMMAND = "python3 scripts/release/notices.py"
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"

# The tables of parts.toml: the keys an entry must have, then those it may have.
TABLES = {
    "part": ({"name": str, "licence": str, "copyright": list, "source": str, "read": list},
             {"partly": list, "version": str, "inside": str, "commit": str, "texts": list, "systems": list, "packages": str,
              "note": str}),
    "crate": ({"crates": list, "source": str, "commit": str}, {"texts": list, "from": str, "missing": str}),
    "carries": ({"crate": str, "where": list, "what": str}, {"folders": list, "built": list, "part": str}),
    "left-out": ({"crates": list, "files": list, "why": str}, {}),
    "origin": ({"crate": str, "file": str, "says": str}, {"here": str, "feature": str}),
    "note": ({"title": str, "facts": str}, {"read": list, "texts": list}),
}
STEPS = {"read": ({"file": str, "pattern": str}, {"crate": str, "is": str, "alike": bool}),
         "built": ({"pattern": str}, {"file": str, "crate": str, "features": str})}

SYSTEMS = {"windows": "Windows", "linux": "Linux", "apple": "macOS"}
PROCESSORS = {"x86_64": "x64", "aarch64": "ARM64"}

# What a licence grants, asks for or refuses, in words of its body: its text is known by them, and one text has to have all
# of them. A file that only names a licence hasn't got them, nor one that points to it, nor the lines that a licence wants
# at the top of a source file. Where another version says the same, its title is here too. The GNU licences are without
# "-only" and "-or-later", which their texts don't say. Not a list of what is allowed. No text counts for a licence that
# isn't here: read its text, and add words of it.
KNOWN = {
    "0BSD": ["for any purpose with or without fee is hereby granted.", "all warranties with regard to this software"],
    "Apache-2.0": ["each contributor hereby grants to you a perpetual worldwide non exclusive no charge royalty free irrevocable "
                   "copyright license",
                   "you must cause any modified files to carry prominent notices stating that you changed the files",
                   "you may choose to offer and charge a fee for acceptance of support warranty indemnity"],
    "Bitstream-Vera": ["obtaining a copy of the fonts accompanying this license",
                       "no copy of one or more of the font software typefaces may be sold by itself"],
    "BSD-2-Clause": ["redistribution and use in source and binary forms with or without modification are permitted",
                     "redistributions in binary form must reproduce the above copyright notice"],
    "BSD-3-Clause": ["redistribution and use in source and binary forms with or without modification are permitted",
                     "redistributions in binary form must reproduce the above copyright notice",
                     "endorse or promote products derived from this software without specific prior written permission"],
    "BSL-1.0": ["any person or organization obtaining a copy of the software and accompanying documentation covered by this "
                "license",
                "must be included in all copies of the software in whole or in part"],
    "CC0-1.0": ["affirmer hereby overtly fully permanently irrevocably and unconditionally waives",
                "should any part of the waiver for any reason be judged legally invalid or ineffective"],
    "GPL-2.0": ["gnu general public license version 2 june 1991",
                "you may copy and distribute verbatim copies of the program s source code as you receive it",
                "you must cause any work that you distribute or publish that in whole or in part contains or is derived from "
                "the program"],
    "GPL-3.0": ["gnu general public license version 3 29 june 2007",
                "you may convey verbatim copies of the program s source code as you receive it",
                "you may convey a covered work in object code form under the terms of sections 4 and 5"],
    "HPND-sell-variant": ["and sell this software and its documentation for any purpose is hereby granted without fee",
                          "no representations about the suitability of this software for any purpose"],
    "IJG": ["this software or portions thereof for any purpose without fee subject to these conditions",
            "the accompanying documentation must state that this software is based in part on the work of the independent jpeg "
            "group"],
    "ISC": ["is hereby granted provided that the above copyright notice and this permission notice appear in all copies",
            "all warranties with regard to this software"],
    "LGPL-2.1": ["gnu lesser general public license version 2.1 february 1999",
                 "you may copy and distribute verbatim copies of the library s complete source code as you receive it",
                 "combine or link a work that uses the library with the library to produce a work containing portions of the "
                 "library"],
    "LLVM-exception": ["portions of this software are embedded into an object form of such source code",
                       "if you combine or link compiled forms of this software with software that is licensed under the gplv2"],
    "MIT": ["permission is hereby granted free of charge to any person obtaining a copy of this software",
            "shall be included in all copies or substantial portions of the software",
            "provided as is without warranty of any kind"],
    "MIT-CMU": ["for any purpose and without fee is hereby granted provided that the above copyright notice",
                "advertising or publicity pertaining to distribution of the software without specific written"],
    "MIT-Modern-Variant": ["permission is hereby granted without written agreement and without license or royalty fees",
                           "be liable to any party for direct indirect special incidental or consequential damages"],
    "MPL-2.0": ["mozilla public license version 2.0",
                "each contributor hereby grants you a world wide royalty free non exclusive license",
                "all distribution of covered software in source code form including any modifications that you create or to "
                "which you contribute must be under the terms of this license"],
    "MS-RL": ["each contributor grants you a non exclusive worldwide royalty free copyright license",
              "you must provide recipients the source code to that file along with a copy of this license"],
    "OFL-1.1": ["sil open font license version 1.1", "any person obtaining a copy of the font software",
                "neither the font software nor any of its individual components in original or modified versions may be sold by "
                "itself"],
    "Unicode-3.0": ["any person obtaining a copy of data files and any associated documentation",
                    "this copyright and permission notice appear with all copies of the data files or software"],
    "Unlicense": ["anyone is free to copy modify publish use compile sell or distribute this software",
                  "we make this dedication for the benefit of the public at large"],
    "Zlib": ["to use this software for any purpose including commercial applications and to alter it and redistribute it "
             "freely",
             "altered source versions must be plainly marked as such"],
}
HINT = "KNOWN in notices.py has no words of"
ADVICE = f": {LIST} can only leave it out, with [[left-out]] and the reason"
# A licence expression has names, and these between two of them. Only the GNU licences have the endings.
NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9.-]*\+?")
JOINED = ("AND", "OR", "WITH")
GNU = re.compile(r"(?i)^((?:[AL]?GPL|GFDL)-\d[\d.]*)(?:-only|-or-later|\+)$")
# Licences that ask for the source: the entry says where it is.
COPYLEFT = re.compile(r"(?i)\b(?:[AL]?GPL|MPL|EPL|CDDL)-")

# A file with a licence or with the names of others, by its own name or its folder's.
OTHERS = r"authors|contributors|credits|acknowledge?ments?|attributions?|notice|patents|reuse\.toml|third[-_ ]?party"
LICENCE = re.compile(r"(?i)(?:^|/)(?:licen[cs]es/.+|\.reuse/dep5|[^/]+\.license|"
                     rf"(?:(?:un)?licen[cs]e|copying|copyright|{OTHERS})[^/]*)$")
# Source code and data about licences have such names too.
CODE = re.compile(r"(?i)\.(?:rs|c|h|cc|cpp|cxx|s|asm|py|json|html)$")
# Where the text of a crate's own licence is. One deeper in the crate is for something else in it.
OWN = re.compile(rf"(?i)(?:licen[cs]es/)?(?!{OTHERS}|[^/]*third[-_ ]?party)[^/]+")
# Folders that aren't compiled into a program.
ASIDE = re.compile(r"(?i)(?:^|/)(?:(?:auto)?tests?|bench(?:es)?|examples?|docs?|fuzz|test[-_]?data|ci|\.github)/")
# Source code says something in its comments, and a page in its paragraphs. Any other text can do both.
SOURCE = re.compile(r"(?i)\.(?:rs|c|h|cc|cpp|cxx|hpp|m|mm|s|asm|inc|inl|pl|lua|js|slint|svg|xml|xsd|swift|metal|wgsl|glsl"
                    r"|hlsl)$")
PAGE = re.compile(r"(?i)(?:^|/)(?:readme[^/]*|[^/]+\.md)$")
# Settings of cargo and of other tools.
SETTINGS = re.compile(r"(?i)(?:^|/)(?:\.[^/]+(?:/.+)?|[^/]+\.(?:toml(?:\.orig)?|lock|ya?ml))$")
# More than Rust: C, compiled code, fonts, pictures. It is often somebody else's, and no manifest says so. So is a file with
# another name that isn't text.
FOREIGN = re.compile(r"(?i)\.(?:c|cc|cpp|cxx|m|mm|s|asm|a|lib|dll|so|dylib|o|obj|wasm|ttf|otf|woff2?|svg|png|jpe?g|gif|webp|ico"
                     r"|icns|slint)$")

COMMENT = re.compile(r"^[ \t]*/\*.*?\*/|<!--.*?--!?>|<copyright>.*?</copyright>|(?:^[ \t]*//[^\n]*(?:\n|\Z))+"
                     r"|(?:^[ \t]*(?:#+|;+|--+)(?:[ \t][^\n]*)?(?:\n|\Z))+", re.S | re.M)
MARKS = re.compile(r"^[ \t]*(?:/\*+!?|\*+/?|//+!?|<!--|<copyright>(?:<!\[CDATA\[)?|(?:#+|;+|--+)(?=[ \t]|$))"
                   r"|[ \t]*(?:\*+/|--!?>|(?:\]\]>)?</copyright>)$", re.M)
# A copyright line, and not a sentence about one ("the above copyright notice"). It can go over two lines of a comment, so it
# is looked for without the comment's marks.
HOLDER = re.compile(r"SPDX-FileCopyrightText:|©|\([cC]\)(?= *(?:19|20)\d\d)"
                    r"|\b(?i:copyright)\b[:,]?\s*(?:[-–—]+\s*)?(?i:(?:by|the)\s+)*(?=\([cC]\)|\d|[A-Z])"
                    r"(?!(?i:and|or|notices?|holders?|owners?|statements?|files?|laws?|licen[cs]es?)\b)")
# The licence that a file names for itself: all of the line, or what comes before the end of the comment or quotation.
TERMS = re.compile(rb"SPDX-License-Identifier:((?:(?!\*/|--!?>)[^\r\n`])*)")
MAY_HOLD = re.compile(rb"opyright|OPYRIGHT|\xc2\xa9|\([cC]\) *(?:19|20)\d\d")
# What comments call the licences, by a word of the name a manifest has for them. One that isn't the crate's own may be of
# code from elsewhere. Each way starts with plain letters: so all the source is searched in a second.
CALLED = {
    "Apache": "Apache",
    "BSD": r"BSD-\d|BSD\W+(?:style\W+)?[Ll]icen[cs]e|lause\W+BSD",
    "BSL": r"Boost\W+Software",
    "CC0": r"CC0\b(?<!\wCC0)|Creative\W+Commons|ublic\W+[Dd]omain",
    "GPL": r"GPL(?<![^\WAL]GPL)|General\W+Public",
    "ISC": r"ISC\b(?<!\wISC)",
    "MIT": r"MIT\b(?<!\wMIT)",
    "MPL": r"MPL\b(?<!\wMPL)|Mozilla\W+Public",
    "OFL": r"OFL\b(?<!\wOFL)|Open\W+Font",
    "Unlicense": "Unlicense",
    "Zlib": r"Zlib\)(?<=\(Zlib\))|lib\W+[Ll]icen[cs]e",
    "of the original": r"riginal\W+[Ll]icen[cs]e",
}
# And one with any other name: "licensed under X", "licence: X", "under the terms of X", "under the X licence". FIRST goes to
# where the name is. OWN stands for the names of the crate's own licences.
FIRST = (r"\W++(?:(?:the|terms|conditions|of|an?|either|one|both|any|these|this|same|following|version|v?\d[\d.]*|clause|new"
         r"|simplified|revised|gnu|sil)\W++)*+(?!(?:OWN)(?![a-uw-z]))")
UNDER = "|".join(
    [rf"{said}(?i:[cs](?:(?:ed|ing)\W+under|es?:(?!\W+see\b)){FIRST}\w)" for said in ("icen", "ICEN")]
    + [rf"{said}(?<!\w.....)(?i:(?:\W+(?:the|same))*\W+(?:terms|conditions|licen[cs]e)\W+of{FIRST}(?!licen)\w"
       rf"|{FIRST}(?!licen)(?:\w++(?:[^\w.]|\.(?=\w))++){{1,6}}?licen[cs]e\b)" for said in ("under", "Under", "UNDER")])
# A quote ends its sentence with a full stop, or right before one; what closes a bracket can stand between. The "!" of a name
# such as "`matches!`" is none. Else words that follow in the same paragraph belong to it. A paragraph ends with a line without
# a word, at a comment of another kind ("///" says something of the code, and "//" before it doesn't), and where something is
# left to do.
CLOSED = r"[\"'`)\]*_>»”’]*"
STOP = r"(?:\.|[!?](?!`))"
STOPPED = re.compile(rf"{STOP}{CLOSED}$")
GOES_ON = re.compile(rf"(?!{CLOSED}{STOP}++(?![^\W_]))[\W_]*[^\W_]")
KIND = re.compile(r"[ \t]*(//[/!]?)?")
TO_DO = re.compile(r"(?:TODO|FIXME|XXX)\b")
# "§", written in UTF-8 and read as if each byte were a sign of its own, is "Â§"; "’" is "â€™".
GARBLED = re.compile("\ufffd|[ÂÃ][\u0080-\u00bf]|â€")


class Refused(Exception):
    """The notices can't be made, or aren't what they must be. The message says why, a line for each reason."""


class NotMeasured(Exception):
    """Nothing was found out: cargo or a crate's archive isn't there."""


@dataclass(frozen=True)
class Crate:
    """A crate, as cargo describes it."""
    name: str
    version: str
    licence: str  # as its manifest names it, "" when that only names a file
    authors: tuple[str, ...]
    source: str
    archive: Path
    checksum: str
    linked: frozenset[str]  # the targets whose programs it is compiled into
    building: frozenset[str]  # the targets it only helps to build for
    features: frozenset[tuple[str, str]] = frozenset()  # what it is compiled with, as (target, feature)
    offers: frozenset[str] = frozenset()  # all the features its manifest has

    @property
    def key(self) -> str:
        return f"{self.name}@{self.version}"

    def __str__(self) -> str:
        return f"{self.name} {self.version}"


@dataclass
class Contents:
    """What was read from a crate's archive, by path."""
    commit: str = ""  # the one it was published from
    licences: dict[str, str] = field(default_factory=dict)
    left: set[str] = field(default_factory=set)  # the files left out
    said: list[tuple[str, str]] = field(default_factory=list)  # the passages with a copyright line
    terms: dict[str, str] = field(default_factory=dict)  # each licence a source file names, and the first that does
    others: list[tuple[str, str, str]] = field(default_factory=list)  # what else names another: path, passage, words
    asked: dict[str, str] = field(default_factory=dict)  # the files an entry reads
    quoted: dict[str, str] = field(default_factory=dict)  # the words an entry quotes, and the first file that says them
    foreign: list[str] = field(default_factory=list)


def decoded(data: bytes, where: str, advice: str = "") -> str:
    """What a text says. Refused unless it is UTF-8, without the signs that only other files have."""
    try:
        text = data.decode("utf-8-sig")
    except UnicodeDecodeError as e:
        raise Refused(f"{where} isn't UTF-8: {e}{advice}") from e
    if found := re.search(r"[\0-\x08\x0e-\x1a\x1c-\x1f]", text):
        raise Refused(f"{where} isn't a text: it has the sign {found[0]!r}{advice}")
    return text


def text_of(data: bytes, where: str, advice: str = "") -> str:
    """A text, its lines ended by LF."""
    lines = decoded(data, where, advice).replace("\r\n", "\n").replace("\r", "\n").split("\n")
    return "\n".join(line.rstrip() for line in lines).strip("\n")


def sound(text: str, where: str) -> str:
    """A text to print. Refused when it was read in a wrong encoding before: no name is printed garbled."""
    if found := GARBLED.search(text):
        raise Refused(f"{where} was read in a wrong encoding before: {text[found.start():][:20]!r}")
    return text


def plain(data: bytes) -> str:
    """What a file says, only to look something up. A font has its names in UTF-16: they read without the zeros."""
    return data.replace(b"\0", b"").decode("utf-8-sig", "replace")


def is_text(data: bytes) -> bool:
    """Whether a file can be read."""
    try:
        decoded(data, "")
    except Refused:
        return False
    return True


def differs(text: str, read: dict, version: str) -> str:
    """What is wrong with what an entry says about a file: the pattern's groups, joined by dots, are its version."""
    found = re.search(read["pattern"], text)
    if found is None:
        return f"doesn't have {read['pattern']!r} any more"
    said, wanted = ".".join(found.groups()), read.get("is", version)
    return f"says {said}, and {LIST} says {wanted or 'nothing'}" if said and said != wanted else ""


def flat(text: str) -> str:
    """A text without its line breaks and indents, to compare it with another."""
    return " ".join(text.split())


def unmarked(text: str) -> str:
    """What comments say, without their marks, line breaks and indents."""
    return flat(MARKS.sub("", text))


def listed(said: list[str]) -> str:
    """As in a sentence: "A, B and C"."""
    return " and ".join(filter(None, [", ".join(said[:-1]), *said[-1:]]))


# --- What cargo says ---

def cargo(root: Path, *arguments: str) -> str:
    try:
        return subprocess.run(["cargo", "--color", "never", *arguments], cwd=root, capture_output=True, check=True,
                              encoding="utf-8").stdout
    except FileNotFoundError as e:
        raise NotMeasured("cargo isn't here") from e
    except subprocess.CalledProcessError as e:
        raise NotMeasured(f"cargo {arguments[0]} failed:\n{e.stderr.strip()}") from e


def targets(root: Path) -> list[str]:
    """The targets Shellglow is built for. They are deny.toml's, so that both look at the same crates."""
    every = tomllib.loads((root / "deny.toml").read_text(encoding="utf-8"))["graph"]["targets"]
    for target in every:
        if not any(part in target for part in SYSTEMS) or target.split("-")[0] not in PROCESSORS:
            raise Refused(f"deny.toml has the target {target}, which this script has no name for")
    return every


def names(tree: str) -> dict[tuple[str, str], set[str]]:
    """The crates `cargo tree --prefix none --format "{p}|{f}"` prints, as (name, version), and their features. Without
    Shellglow's own."""
    found: dict[tuple[str, str], set[str]] = {}
    for line in filter(None, tree.splitlines()):
        read = re.fullmatch(r"(\S+) v(\S+)((?: \([^()]*\))*)\|(\S*)(?: \(\*\))?", line)  # (*) is for one shown before
        if not read:
            raise Refused(f"cargo tree says something new: {line!r}")
        # What can follow the version: (proc-macro), or where a crate not from crates.io is from.
        if not set(re.findall(r"\(([^()]*)\)", read[3])) - {"proc-macro"}:
            found.setdefault((read[1], read[2]), set()).update(filter(None, read[4].split(",")))
        elif not read[1].startswith("shellglow-"):
            raise Refused(f"{read[1]} {read[2]} is neither from crates.io nor Shellglow's own: its notices aren't read here")
    return found


def graph(root: Path) -> list[Crate]:
    """The crates of the programs and of their build, over all targets. The whole workspace is asked for, because the
    packages are built from it: the features its members ask for add up."""
    packages = json.loads(cargo(root, "metadata", "--locked", "--format-version", "1"))["packages"]
    lock = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
    checksums = {(p["name"], p["version"]): p.get("checksum", "") for p in lock["package"]}
    every = targets(root)
    asked = [(edges, target) for edges in ("normal,no-proc-macro", "normal,build") for target in every]
    with ThreadPoolExecutor(4) as pool:
        trees = list(pool.map(lambda a: names(cargo(root, "tree", "--locked", "--edges", a[0], "--target", a[1],
                                                    "--prefix", "none", "--format", "{p}|{f}")), asked))
    linked, building = dict(zip(every, trees)), dict(zip(every, trees[len(every):]))
    crates = []
    for p in packages:
        key = (p["name"], p["version"])
        here = frozenset(t for t in every if key in linked[t])
        tool = frozenset(t for t in every if key in building[t]) - here
        if here or tool:
            # …/registry/src/<index>/<crate>/Cargo.toml was unpacked from …/registry/cache/<index>/<crate>.crate.
            folder = Path(p["manifest_path"]).parent
            archive = folder.parents[2] / "cache" / folder.parent.name / f"{folder.name}.crate"
            features = frozenset((t, name) for t in here or tool for name in (linked if here else building)[t][key])
            crates.append(Crate(*key, p["license"] or "", tuple(p["authors"]), p["source"], archive, checksums[key],
                                here, tool, features, frozenset(p["features"])))
    return crates


# --- What the archives hold ---

def pieces(path: str, text: str, wanted: Callable[[str], object]) -> list[str]:
    """The comments or paragraphs of a file that say what is wanted. In a text that is neither source code nor a page, those
    are its comments, and the paragraphs that say it outside of them."""
    paragraphs = re.split(r"\n\s*\n", text)
    if PAGE.search(path):
        return [said for said in paragraphs if wanted(said)]
    found = [said for said in COMMENT.findall(text) if wanted(said)]
    if SOURCE.search(path):
        return found
    # The blanks stay, so that both fall into the same paragraphs.
    bare = re.split(r"\n\s*\n", COMMENT.sub(lambda said: re.sub(r"\S", "#", said[0]), text))
    return found + [said for said, without in zip(paragraphs, bare, strict=True) if wanted(without)]


def passages(path: str, text: str) -> list[str]:
    """What has a copyright line, without the marks of a comment."""
    found = pieces(path, text, lambda said: HOLDER.search(MARKS.sub("", said)))
    return [textwrap.dedent(MARKS.sub("", said)).strip("\n") for said in found]


def after(path: str, text: str, says: str) -> list[tuple[int, str]]:
    """The line these words end in, and what follows them in their paragraph, each time the file says them."""
    found, comments = [], [said.span() for said in COMMENT.finditer(text)]
    for quote in re.finditer(re.escape(says), text):
        at = quote.end()
        inside = [end for start, end in comments if start < at <= end]
        first, *lines = text[at:inside[0] if inside else len(text)].split("\n")
        if not inside and SOURCE.search(path):  # as in a comment behind code: what follows it is code again
            first, lines = "" if says.endswith("*/") else first.partition("*/")[0], []
        kind, rest = KIND.match(text, text.rfind("\n", 0, at) + 1)[1], [first]
        for line in lines:
            said = unmarked(line)
            if not re.search(r"[^\W_]", said) or KIND.match(line)[1] != kind or TO_DO.match(said):
                break
            rest.append(said)
        found.append((text.count("\n", 0, at) + 1, " ".join(rest)))
    return found


@cache
def names_of_others(licence: str) -> re.Pattern[bytes]:
    """Finds what comments call the licences that aren't in this expression."""
    own = [re.escape(name.split("-")[0]) for name in NAME.findall(licence) if name not in JOINED]
    own += [said for name, said in CALLED.items() if name in licence]
    ways = [said for name, said in CALLED.items() if name not in licence]
    return re.compile("|".join([*ways, UNDER.replace("OWN", "|".join(own) or "(?!)")]).encode())


def others(path: str, source: bytes, licence: str) -> list[tuple[str, str]]:
    """What names another licence than this, each with the words it does it with. A copyright line in it is printed, but says
    nothing of that licence's text."""
    names, found = names_of_others(licence), []

    def other(said: str) -> re.Match[bytes] | None:
        return names.search(TERMS.sub(b"", said.encode("utf-8")))

    for said in pieces(path, plain(source), other) if names.search(source) else []:
        name = other(said)
        found.append((said, flat(plain(name.string[max(0, name.start() - 40):name.end() + 20]))))
    return found


def look(crate: Crate, folders: list[str] | None, asked: set[str], leave: set[str], quotes: set[str]) -> Contents:
    """Reads a crate's archive, in memory. `folders` are those that reach the programs; None is all of them."""
    try:
        data = crate.archive.read_bytes()
    except OSError as e:
        raise NotMeasured(f"{crate}: its archive isn't there: {e}") from e
    if hashlib.sha256(data).hexdigest() != crate.checksum:
        raise Refused(f"{crate}: its archive isn't the one Cargo.lock names")
    got = Contents()
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
        for member in archive:
            if not member.isfile():
                continue
            path = member.name.split("/", 1)[1]
            if path == ".cargo_vcs_info.json":
                got.commit = json.loads(archive.extractfile(member).read()).get("git", {}).get("sha1", "")
            if path in asked:
                got.asked[path] = plain(archive.extractfile(member).read())
            if ASIDE.search(path):
                continue
            where, licence = f"{crate}: {path}", LICENCE.search(path) and not CODE.search(path)
            if not licence and FOREIGN.search(path):
                got.foreign.append(path)
            if path in leave:
                got.left.add(path)
            elif licence:
                got.licences[path] = sound(text_of(archive.extractfile(member).read(), where, ADVICE), where)
            elif not SETTINGS.search(path) and (SOURCE.search(path) or not FOREIGN.search(path)):
                source = archive.extractfile(member).read()
                if not (SOURCE.search(path) or PAGE.search(path) or is_text(source)):
                    got.foreign.append(path)
                    continue
                if folders is not None and not path.startswith(tuple(folders)):
                    continue
                decoded(source, where, ADVICE)  # [[carries]] doesn't make up for source code or a page that nobody can read
                for line in TERMS.finditer(source):
                    if expression(said := flat(plain(line[1]))):
                        got.terms.setdefault(said, path)
                    else:
                        got.others.append((path, plain(line[0]), flat(plain(line[0]))))
                if MAY_HOLD.search(source):
                    got.said += [(path, sound(said, where)) for said in passages(path, text_of(source, where))]
                if not PAGE.search(path):  # a page compares licences
                    got.others += [(path, *other) for other in others(path, source, crate.licence)]
                text = plain(source) if quotes else ""
                for quote in quotes:  # its longest word first, to be fast
                    if max(quote.split(), key=len) in text and quote in unmarked(text):
                        got.quoted.setdefault(quote, path)
    return got


def lacks(of: object, licence: str, texts: list[str]) -> str:
    """The licence of a crate, a part or a file, when the texts don't cover it, else "". One side of an OR is enough; an
    AND needs both, and a WITH the text of the exception too. Says as well which names in it KNOWN has no words of. What
    isn't a licence expression as a whole is refused: no word of it is passed over."""
    words = [re.sub(r"[^a-z0-9.]+", " ", text.lower()) for text in texts]
    there = {name for name, parts in KNOWN.items() if any(all(part in w for part in parts) for w in words)}
    if not licence:
        return "" if there else "which its manifest doesn't name either" + (f" ({HINT} any text of it)" if texts else "")
    # Small letters and capitals make no other name, and AND, OR and WITH can be in small letters. Cargo reads "/" as OR.
    names = {name.lower(): name for name in KNOWN}
    tokens = [token.upper() if token in ("and", "or", "with") else token
              for token in re.findall(r"[()]|[^\s()]+", licence.replace("/", " OR "))]
    unknown: list[str] = []
    wrong = Refused(f"{of}: {licence!r} isn't a licence expression")

    def comes(token: str) -> bool:
        return tokens[:1] == [token] and bool(tokens.pop(0))

    def either() -> bool:
        covered = both()
        while comes("OR"):
            covered = both() or covered
        return covered

    def both() -> bool:
        covered = one()
        while comes("AND"):
            covered = one() and covered
        return covered

    def one() -> bool:
        if comes("("):
            covered = either()
            if not comes(")"):
                raise wrong
            return covered
        covered = named(exception=False)
        return named(exception=True) and covered if comes("WITH") else covered

    def named(exception: bool) -> bool:
        said = tokens.pop(0) if tokens else ""
        name = names.get(GNU.sub(r"\1", said).lower(), "")
        # An exception stands after WITH, and nothing else does.
        if not NAME.fullmatch(said) or said in JOINED or name and name.endswith("-exception") != exception:
            raise wrong
        unknown.extend([] if name else [said])
        return name in there

    covered = either()
    if tokens:
        raise wrong
    return "" if covered else licence + (f" ({HINT} {', '.join(unknown)})" if unknown else "")


@cache
def expression(said: str) -> bool:
    """Whether these words are a licence expression, with names KNOWN has or others."""
    try:
        return said != "" and lacks("", said, []) != ""
    except Refused:
        return False


# --- What is kept by hand ---

def checked(entry: object, keys: tuple[dict, dict], where: str) -> None:
    """The entry has the keys it must have, no other than it may have, and nothing empty."""
    must, may = keys
    if not isinstance(entry, dict):
        raise Refused(f"{LIST}: {where} isn't a table")
    if absent := sorted(must.keys() - entry.keys()):
        raise Refused(f"{LIST}: {where} has no {', '.join(absent)}")
    for key, value in entry.items():
        kind = {**must, **may}.get(key)
        if kind is None:
            raise Refused(f"{LIST}: {where} has {key}, which means nothing there")
        # A part can be without a copyright line, and says so with an empty list.
        if not isinstance(value, kind) or (not value and key != "copyright"):
            raise Refused(f"{LIST}: {key} in {where} has to be a {kind.__name__} with something in it")
        if kind is list and key not in STEPS and not all(isinstance(item, str) and item for item in value):
            raise Refused(f"{LIST}: {key} in {where} has to be a list of texts")


def load(root: Path) -> dict[str, list[dict]]:
    """The entries of parts.toml, by table."""
    try:
        rows = tomllib.loads(sound(text_of((root / LIST).read_bytes(), LIST), LIST))
    except tomllib.TOMLDecodeError as e:
        raise Refused(f"{LIST}: {e}") from e
    if unknown := sorted(rows.keys() - TABLES.keys()):
        raise Refused(f"{LIST}: no table is called {', '.join(unknown)}")
    for table, keys in TABLES.items():
        for number, entry in enumerate(rows.setdefault(table, []), 1):
            checked(entry, keys, f"[[{table}]] number {number}")
            if "feature" in entry and "@" not in entry["crate"]:
                raise Refused(f"{LIST}: {entry['crate']} has a feature, {entry['feature']}: that needs the version, name@version")
            for key, keys_of_step in STEPS.items():
                for step in entry.get(key, []):
                    where = f"{key} of {entry.get('name') or entry.get('title') or entry['crate']}"
                    checked(step, keys_of_step, where)
                    if ("file" in step) == ("features" in step) or {"crate", "features"} <= step.keys():
                        raise Refused(f"{LIST}: {where} has to have a file, which can be a crate's, or else features")
                    if "alike" in step and (table != "part" or "crate" not in step):
                        raise Refused(f"{LIST}: {where} has alike, which is for a crate's file that a [[part]] reads")
                    try:
                        re.compile(step["pattern"])
                    except re.error as e:
                        raise Refused(f"{LIST}: the pattern in {where} isn't one: {e}") from e
            if "folders" in entry and not ("{}" in "".join(entry["folders"]) and {"built", "part"} <= entry.keys()):
                raise Refused(f"{LIST}: {entry['crate']} has folders, which need {{}} for the one built finds, and a part")
    named = {"crate": [key for row in rows["crate"] for key in row["crates"]],
             "carries": [row["crate"] for row in rows["carries"]]}
    for table, there in named.items():
        if twice := [name for name, times in Counter(there).items() if times > 1]:
            raise Refused(f"{LIST}: [[{table}]] names {', '.join(twice)} twice")
    return rows


# --- The file ---

def places(here: set[str] | frozenset[str], every: list[str]) -> str:
    """The systems of these targets, with the processor where not all of a system's are there."""
    said = []
    for part, system in SYSTEMS.items():
        of = [target for target in every if part in target]
        found = [target for target in of if target in here]
        said += [system] if of and found == of else [f"{system} on {PROCESSORS[t.split('-')[0]]}" for t in found]
    return ", ".join(said)


def wrapped(text: str, indent: str = "") -> list[str]:
    """Sentences written by hand, their paragraphs apart, in lines of at most 110 signs."""
    lines: list[str] = []
    for paragraph in re.split(r"\n\s*\n", text.strip()):
        lines += ["", *textwrap.wrap(flat(paragraph), 110, initial_indent=indent, subsequent_indent=indent,
                                     break_long_words=False, break_on_hyphens=False)]
    return lines[1:]


PREFACE = """
Shellglow is free software under the GNU General Public License, version 3 only: its text is in the file LICENSE. Parts
of its packages were written by others. This file names them, with their copyright lines and their licences.

First come the parts that aren't crates: fonts, pictures, libraries and code from elsewhere. Then the crates, the Rust
libraries compiled into the programs, and what they have from each other. Then works that have passages in common with
some of the crates, what was left out and why, and notes. The texts are at the end, each once, under the eight signs the
lists name it with.

After a name stand the licence its publisher names and the systems whose programs it is compiled for; the linker may
drop some of it again. Where a publisher offers a choice, as in "MIT OR Apache-2.0", this file makes none, but for
Slint, which Shellglow uses under the GNU General Public License. The texts that came with a part are here, but for the
ones under LEFT OUT. The notes name the crates that came without the text of their licence.

Libraries of the system, and of the runtime a Flatpak starts on, aren't in the packages. Nor are the tools that only
help to build Shellglow: Cargo.lock in its source names them too.
"""


class Notices:
    """Puts the file together. What is wrong is collected, so that one run shows all of it."""

    def __init__(self, root: Path, crates: list[Crate]) -> None:
        self.root = root
        self.every = targets(root)
        self.rows = load(root)
        self.wrong: list[str] = []
        self.texts: dict[str, Counter[str]] = {}  # by label, each way the text is laid out
        self.used: set[str] = set()  # files of the repository
        self.given: dict[str, list[str]] = {}  # by crate, the texts of the parts in it
        self.placed: dict[str, set[str]] = {}  # by the name of a part, the targets it is there for
        self.carries = {row["crate"]: row for row in self.rows["carries"]}
        self.folders = {name: self.compiled(row, crates) for name, row in self.carries.items()}
        self.contents: dict[Crate, Contents] = {}
        for crate in sorted(crates, key=lambda c: (c.name, c.version)):
            asked = {read["file"] for row in self.rows["part"] + self.rows["note"] for read in row.get("read", [])
                     if self.names(read.get("crate"), crate)}
            asked |= {row["file"] for row in self.rows["origin"] if self.names(row["crate"], crate)}
            folders = None if crate.linked else self.folders.get(crate.name, [])
            quotes = {unmarked(row["says"]) for row in self.rows["origin"] if row["crate"].split("@")[0] == crate.name}
            try:
                self.contents[crate] = look(crate, folders, asked, self.unread(crate), quotes)
            except Refused as e:
                self.wrong.append(str(e))
        self.stop()

    def stop(self) -> None:
        """Stops when something is wrong, and says all of it."""
        if self.wrong:
            raise Refused("\n".join(self.wrong))

    @staticmethod
    def names(said: str | None, crate: Crate) -> bool:
        """An entry names a crate at one version, name@version, or at any, name."""
        return said in (crate.name, crate.key)

    def unread(self, crate: Crate) -> set[str]:
        """The files of a crate that [[left-out]] names."""
        return {file for row in self.rows["left-out"] for name in row["crates"]
                if self.names(name, crate) for file in row["files"]}

    def seen(self, step: dict, pattern: re.Pattern[str], crates: list[Crate]) -> list[tuple[str, str]]:
        """Where a step of `built` looks: the places, and what is there. The features of a crate, one on a line, are in one
        place for each target. Of the repository's files, only those the pattern finds something in."""
        there = [crate for crate in crates if self.names(step.get("crate") or step.get("features"), crate)]
        if "features" in step:
            return [(f"the features of {crate} for {target}",
                     "\n".join(sorted(name for at, name in crate.features if at == target)))
                    for crate in there for target in crate.linked or crate.building]
        if "crate" in step:
            return [(f"{step['file']} of {crate}",
                     look(crate, [], {step["file"]}, self.unread(crate), set()).asked.get(step["file"], "")) for crate in there]
        files = [(path.relative_to(self.root).as_posix(), plain(path.read_bytes()))
                 for path in self.root.glob(step["file"]) if path.is_file()]
        return [(path, text) for path, text in files if pattern.search(text)]

    def compiled(self, row: dict, crates: list[Crate]) -> list[str]:
        """The folders of a crate that a tool of the build compiles. {} in them is what the steps of `built` lead to: each
        finds one thing, the same in all its places, and that takes the place of {} in the next."""
        if "folders" in row and any(crate.linked for crate in crates if crate.name == row["crate"]):
            self.wrong.append(f"{row['crate']}: is in the programs as a whole, not only what a tool of the build compiles of "
                              f"it: {LIST} can't have folders for it")
            return []
        said = ""
        for step in row.get("built", []):
            pattern = re.compile(step["pattern"].replace("{}", re.escape(said)))
            found: dict[str | None, set[str]] = {}  # each thing, and the places it is in
            for place, text in self.seen(step, pattern, crates):
                for match in list(pattern.finditer(text)) or [None]:
                    found.setdefault(match and match[pattern.groups], set()).add(place)
            if len(found) != 1 or None in found:
                says = [f"{thing or 'nothing'} in {min(there)}" + (f" and {len(there) - 1} more" if len(there) > 1 else "")
                        for thing, there in found.items()] or [f"nothing in {step.get('file') or step['features']}"]
                self.wrong.append(f"{row['crate']}: built in {LIST} has to find one thing, and "
                                  f"{f'for {said} ' if said else ''}finds {', '.join(sorted(says))}")
                return []
            said, = found
        return [folder.replace("{}", said) for folder in row.get("folders", [])]

    def targets_of(self, crate: Crate) -> frozenset[str]:
        """The targets whose programs hold something of the crate: also of a build tool, when folders of it go in."""
        return crate.linked or (crate.building if "folders" in self.carries.get(crate.name, {}) else frozenset())

    def named(self, said: str) -> list[Crate]:
        """The crates in the programs that an entry names."""
        return [crate for crate in self.contents if self.names(said, crate) and self.targets_of(crate)]

    def holds(self, said: str) -> set[str]:
        """The targets for whose programs this file has an entry of that name: a crate's, or a part's."""
        return self.placed.get(said, set()).union(*(self.targets_of(crate) for crate in self.named(said)))

    def kept(self, path: str) -> str:
        """A text kept in packaging/notices/texts, or from the top of the repository when it starts with a slash."""
        inside = path[1:] if path.startswith("/") else f"{KEPT}/{path}"
        self.used.add(inside)
        try:
            return sound(text_of((self.root / inside).read_bytes(), inside), inside)
        except OSError:
            self.wrong.append(f"{inside}: isn't there, and {LIST} names it")
        except Refused as e:
            self.wrong.append(str(e))
        return ""

    def label(self, text: str) -> str:
        """Takes a text up, and gives the start of its SHA-256 as its label: so a new text changes no other label."""
        label = hashlib.sha256(flat(text).encode("utf-8")).hexdigest()[:8]
        ways = self.texts.setdefault(label, Counter())
        if ways and flat(next(iter(ways))) != flat(text):
            raise Refused(f"two texts have the label {label}: it has to be longer")
        ways[text] += 1
        return label

    def lines_for(self, found: list[tuple[str, str]]) -> list[str]:
        """A line for each text of an entry: its label, and where it stands."""
        paths: dict[str, list[str]] = {}
        for path, text in sorted(found):
            paths.setdefault(self.label(text), []).append(path)
        return [f"    {label}  {there[0]}" + (f" and {len(there) - 1} more" if there[1:] else "")
                for label, there in paths.items()]

    def evidence(self, name: str, row: dict) -> tuple[set[str], dict[str, bool], list[tuple[str, str]]]:
        """Checks that what an entry reads is there. Gives the targets, the crates, each with whether its source says that it
        has something from there, and the texts it was found in."""
        version = row.get("version", "")
        here: set[str] = set()
        crates: dict[str, bool] = {}
        found: list[tuple[str, str]] = []
        for read in row.get("read", []):
            file = read["file"]
            if "crate" not in read:
                self.used.add(file)
                source = self.root / file
                if wrong := differs(plain(source.read_bytes()) if source.is_file() else "", read, version):
                    self.wrong.append(f"{name}: {file} {wrong}")
                continue
            there = self.named(read["crate"])
            if not there:
                self.wrong.append(f"{name}: {read['crate']} isn't used any more")
            for crate in there:
                got = self.contents[crate]
                here |= self.targets_of(crate)
                crates[str(crate)] = crates.get(str(crate), False) or "alike" not in read
                found += [(path, text) for path, text in [*got.licences.items(), *got.said] if text]
                if wrong := differs(got.asked.get(file, ""), read, version):
                    self.wrong.append(f"{name}: {file} of {crate} {wrong}")
        return here, crates, found

    def parts(self) -> tuple[list[str], list[str]]:
        """The parts that aren't crates, and apart from them the works that only have passages in common with crates."""
        parts: list[str] = []
        common: list[str] = []
        for row in self.rows["part"]:
            name = f"{row['name']} {row.get('version', '')}".strip() + (f", in {row['inside']}" if "inside" in row else "")
            here, crates, found = self.evidence(name, row)
            for read in row["read"]:
                folders = self.folders.get(read.get("crate", "").split("@")[0])
                if folders and not read["file"].startswith(tuple(folders)):
                    self.wrong.append(f"{name}: {read['file']} of {read['crate']} isn't in what the build compiles, "
                                      f"{', '.join(folders)}")
            if "version" in row and not any("is" in read or re.compile(read["pattern"]).groups for read in row["read"]):
                self.wrong.append(f"{name}: nothing it reads says its version")
            of = {system: {t for t in (here if crates else self.every) if part in t} for part, system in SYSTEMS.items()}
            asked = row.get("systems", list(SYSTEMS.values()))
            if "systems" in row:
                self.wrong += [f"{name}: isn't in the programs for {system}" for system in asked if not of.get(system)]
            here = {target for system in asked for target in of.get(system, ())}
            self.placed.setdefault(row["name"], set()).update(here)
            kept = [(path.lstrip("/"), self.kept(path)) for path in row.get("texts", [])]
            files = [self.root / read["file"] for read in row["read"] if "crate" not in read]
            fonts = [path.read_bytes() for path in files if FOREIGN.search(path.name) and path.is_file()]
            for line in row["copyright"]:
                # Its own text first; else the crate's file that has the line. A font has its names in UTF-16.
                has = [(path, text) for path, text in [*kept, *found] if flat(line) in flat(text)]
                if not has and any(line.encode("utf-16-be") in font for font in fonts):
                    continue
                if not has:
                    self.wrong.append(f"{name}: none of its texts says {line!r}")
                elif has[0] not in kept:
                    kept.append(has[0])
            partly = row.get("partly", [])
            for term in [row["licence"], *partly]:
                if term != "public domain" and (missing := lacks(name, term, [text for _, text in kept])):
                    self.wrong.append(f"{name}: has no text of its licence, {missing}")
            inside = [crate for crate, says in crates.items() if says]
            alike = [crate for crate, says in crates.items() if not says]
            for crate in inside:
                self.given.setdefault(crate, []).extend(text for _, text in kept)
            some = f", with parts under {listed(partly)}" if partly else ""
            only = f", only in {row['packages']}" if "packages" in row else ""
            lines = common if alike and not inside else parts
            lines += ["", f"{name} ({row['licence']}{some}): {places(here, self.every)}{only}"]
            lines += [f"    {line}" for line in row["copyright"]]
            lines += wrapped(f"in {', '.join(inside)}", "    ") if inside else []
            lines += wrapped(f"has passages in common with {', '.join(alike)}", "    ") if alike else []
            lines.append(f"    from {row['source']}" + (f" at {row['commit']}" if "commit" in row else ""))
            lines += wrapped(row["note"], "    ") if "note" in row else []
            lines += self.lines_for(kept)
        if common:
            common[:0] = ["", *wrapped("Some comments, constants or steps in the source of the crates named here also appear in "
                                       "these works. That is why their notices are included. How the two are related isn't "
                                       "confirmed. The systems are those of the crates.")]
        return parts, common or ["", "Nothing."]

    def crates(self) -> list[str]:
        lines = []
        entries = {key: row for row in self.rows["crate"] for key in row["crates"]}
        self.wrong += [f"{key}: isn't used, and {LIST} has an entry for it" for key in entries if not self.named(key)]
        for crate, got in self.contents.items():
            if not (here := self.targets_of(crate)):
                continue
            found = [(path, text) for path, text in got.licences.items() if text]
            address = f"https://static.crates.io/crates/{crate.name}/{crate.name}-{crate.version}.crate"
            address = address if crate.source == CRATES_IO else ""
            own = [text for path, text in found if OWN.fullmatch(path)]
            missing = lacks(crate, crate.licence, own)
            if row := entries.get(crate.key):
                origin = f"{row['source']} at {row['commit']}"
                address = address or origin
                if not missing:
                    self.wrong.append(f"{crate.key}: has the text of its licence itself, and {LIST} an entry for it")
                if row["commit"] != got.commit:
                    self.wrong.append(f"{crate.key}: was published from {got.commit}, and {LIST} says {row['commit']}")
                kept = [(path, self.kept(path)) for path in row.get("texts", [])]
                found += [(f"{path.split('/', 1)[-1]} from {row.get('from', origin)}", text) for path, text in kept]
                missing = lacks(crate, crate.licence, own + [text for _, text in kept])
                if bool(missing) != ("missing" in row):
                    self.wrong.append(f"{crate.key}: its entry has no text of {missing}, and doesn't say why" if missing
                                      else f"{crate.key}: its entry says a text is missing, and has it")
            elif missing:
                self.wrong.append(f"{crate}: has no text of its licence, {missing}: {LIST} needs an entry for it")
            texts = [text for _, text in found] + self.given.get(str(crate), [])
            self.wrong += [f"{crate}: {path} is under {other}, and no text here says that: {LIST} needs a part for it"
                           for said, path in got.terms.items()
                           if said != crate.licence and (other := lacks(crate, said, texts))]
            lines += ["", f"{crate} ({crate.licence or 'its manifest names no licence, only a file'}): "
                          f"{places(here, self.every)}"]
            if crate.authors:
                lines += wrapped("by " + ", ".join(re.sub(r"\s*<[^>]*>", "", author) for author in crate.authors), "    ")
            if COPYLEFT.search(crate.licence):
                lines.append(f"    source: {address}")
                if not address:
                    self.wrong.append(f"{crate}: is under {crate.licence}, and nothing says the address of its source")
            lines += self.lines_for(found) + self.lines_for(got.said)
        return lines

    def added(self, crate: Crate, row: dict) -> str:
        """The systems for which a feature adds the code an entry is about, "" for none. As long as there are none, the entry
        only waits. Else it has to say where the notices of that code are."""
        feature, here = row["feature"], row.get("here")
        on = {target for target in self.targets_of(crate) if (target, feature) in crate.features}
        where = places(on, self.every)
        code = f"what {row['file']} has there: {unmarked(row['says'])!r}"
        if feature not in crate.offers:
            self.wrong.append(f"{crate}: has no feature {feature}, and {LIST} says that it adds {code}")
        elif on and here is None:
            self.wrong.append(f"{crate}: its feature {feature} is on for {where}, and adds {code}. {LIST} has to say which entry "
                              f"has the notices of that")
        elif on and (without := on - self.holds(here)):
            self.wrong.append(f"{crate}: its feature {feature} is on for {where}, and {here}, which has the notices of what it "
                              f"adds, isn't there for {places(without, self.every)}")
        elif here is not None and not on:
            self.wrong.append(f"{crate}: its feature {feature} isn't on in the programs, and {LIST} says that {here} has the "
                              f"notices of what it adds")
        return where

    def goes_on(self, crate: Crate, row: dict) -> int:
        """The line in which an entry that quotes only the start of a sentence ends, else 0."""
        says = re.sub(r"\n[^\w\n]*$", "", row["says"])  # without the mark of a comment at its end, such as "//!"
        rest = after(row["file"], self.contents[crate].asked[row["file"]], says)
        # Behind a full stop only a name or a number goes on, as in "0.6".
        goes_on = re.compile(r"[^\W_]") if STOPPED.search(unmarked(says)) else GOES_ON
        return next((line for line, more in rest if goes_on.match(more)), 0)

    def sayings(self, here: bool) -> list[str]:
        """What source code says about where it is from: of something that has an entry in this file, or of anything else."""
        said = []
        for row in self.rows["origin"]:
            if ("here" in row) != here:
                continue
            # What a feature adds is looked at in the tools of the build too: they can get into the programs.
            there = [crate for crate in self.contents if self.names(row["crate"], crate)
                     and ("feature" in row or self.targets_of(crate))
                     and row["says"] in self.contents[crate].asked.get(row["file"], "")]
            if not there:
                self.wrong.append(f"{row['crate']}: {row['file']} doesn't say {row['says']!r} any more")
            self.wrong += [f"{crate}: {row['file']} goes on after {row['says']!r} in line {line}: {LIST} has to quote the whole "
                           "sentence, or to the end of its paragraph" for crate in there if (line := self.goes_on(crate, row))]
            if here and not self.named(row["here"]) and row["here"] not in self.placed:
                self.wrong.append(f"{row['crate']}: {row['file']} has something from {row['here']}, which has no entry: "
                                  f"{LIST} needs a part for it")
                continue
            entry = f" ({row['here']})" if here else ""
            for crate in there:
                on = self.added(crate, row) if "feature" in row else ""
                if on or "feature" not in row:
                    by = f", with its feature {row['feature']} for {on}" if on else ""
                    said.append((f"{crate}{by}", row["file"], row["says"], entry))
        return [line for crate, file, says, entry in sorted(said)
                for line in wrapped(f'{crate}, {file}: "{unmarked(says)}"{entry}', "    ")]

    def from_each_other(self) -> list[str]:
        if not (said := self.sayings(here=True)):
            return ["", "Nothing."]
        return ["", *wrapped("The source of these crates says that some of it is from something with an entry of its own in this "
                             "file. The name of that entry stands at the end: its notices are there."), "", *said]

    def left_out(self) -> list[str]:
        lines = []
        for row in self.rows["left-out"]:
            for name in row["crates"]:
                there = {path for crate, got in self.contents.items() if self.names(name, crate) for path in got.left}
                self.wrong += [f"{name}: has no {file} to leave out" for file in row["files"] if file not in there]
            # The others only help to build: no file of theirs is printed, but each has to be read.
            if here := [name for name in row["crates"] if self.named(name)]:
                lines += ["", *wrapped(f"{', '.join(row['files'])} of {', '.join(here)}"), *wrapped(row["why"], "    ")]
        return lines or ["", "Nothing."]

    def notes(self) -> list[str]:
        lines = []
        for row in self.rows["note"]:
            self.evidence(row["title"], row)
            lines += ["", row["title"], "", *wrapped(row["facts"], "    ")]
            lines += self.lines_for([(path, self.kept(path)) for path in row.get("texts", [])])
        without = [row for row in self.rows["crate"] if "missing" in row]
        if without:
            lines += ["", "Crates without the text of their licence", ""]
            lines += wrapped("The text isn't in the archives of these crates, nor in their repositories at the commits named "
                             "here.", "    ")
            for row in without:
                lines += ["", *wrapped(f"{', '.join(row['crates'])}, from {row['source']} at {row['commit']}: {row['missing']}",
                                       "    ")]
        if said := self.sayings(here=False):
            lines += ["", "What source code says about where it is from, and its terms", ""]
            lines += wrapped("These sentences stand in the source of the crates named. They say where some of it is from, or "
                             "give its terms: the public domain, or a permission. Not every sentence is here that is about "
                             "Rust's own library, ideas, standards, papers or tests, about values such as the numbers of an "
                             "interface, or about code that isn't compiled for these programs.", "    ")
            lines += ["", *said]
        return lines or ["", "None."]

    def unnamed(self) -> None:
        """What is there and no entry names, and entries for what isn't there."""
        for crate, got in self.contents.items():
            known = tuple(self.carries.get(crate.name, {}).get("where", []))
            if new := [path for path in got.foreign if not path.startswith(known)]:
                more = f" and {len(new) - 1} more" if new[1:] else ""
                self.wrong.append(f"{crate}: carries {new[0]}{more}: {LIST} has to say what that is")
            rows = [row for row in self.rows["origin"] if self.names(row["crate"], crate)]
            says = [row["says"] for row in rows]
            patterns = [read["pattern"] for row in self.rows["part"] + self.rows["note"] for read in row.get("read", [])
                        if self.names(read.get("crate"), crate)]
            self.wrong += [f"{crate}: {path} names a licence that isn't the crate's: {words!r}: {LIST} needs an entry for that"
                           for path, comment, words in got.others if not any(said in comment for said in says)
                           and not any(re.search(pattern, comment) for pattern in patterns)]
            # What one version says about where it is from, another can say in another file.
            there = [unmarked(row["says"]) for row in rows if row["says"] in got.asked.get(row["file"], "")]
            self.wrong += [f"{crate}: {path} says {quote!r}, and {LIST} names another file or version for that"
                           for quote, path in got.quoted.items() if not any(quote in said for said in there)]
        for name, row in self.carries.items():
            foreign = [path for crate, got in self.contents.items() if crate.name == name for path in got.foreign]
            self.wrong += [f"{name}: carries nothing in {place}, and {LIST} says {row['what']!r}"
                           for place in row["where"] + self.folders[name]
                           if not any(path.startswith(place) for path in foreign)]
            read = {entry["crate"].split("@")[0] for part in self.rows["part"] if part["name"] == row.get("part")
                    for entry in part["read"] if "crate" in entry}
            if "part" in row and name not in read:
                self.wrong.append(f"{name}: carries {row['part']}, and no part of {LIST} with that name is read there")
        there = [path for folder in (KEPT, FONTS) for path in sorted((self.root / folder).rglob("*")) if path.is_file()]
        for path in (path.relative_to(self.root).as_posix() for path in there):
            if path not in self.used and (path.startswith(KEPT) or FOREIGN.search(path)):
                self.wrong.append(f"{path}: no entry of {LIST} names it")

    def make(self) -> str:
        version = tomllib.loads((self.root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
        title = f"Shellglow {version}: the notices of what others wrote"
        # A paragraph on where the source of all this is would come after the preface.
        lines = [title, "=" * len(title), "", *wrapped(PREFACE)]
        parts, common = self.parts()
        for heading, entries in [("PARTS THAT AREN'T CRATES", parts), ("CRATES", self.crates()),
                                 ("WHAT CRATES HAVE FROM EACH OTHER", self.from_each_other()),
                                 ("WORKS WITH PASSAGES IN COMMON", common), ("LEFT OUT", self.left_out()),
                                 ("NOTES", self.notes())]:
            lines += ["", "", heading, "-" * len(heading), *entries]
        self.unnamed()
        self.stop()
        lines += ["", "", "TEXTS"]
        for label, ways in sorted(self.texts.items()):
            # Texts that differ only in line breaks and indents are one: laid out as most of them are.
            text = min(ways, key=lambda way: (-ways[way], way))
            lines += ["", f"{'=' * 40} {label} {'=' * 40}", "", text]
        return "\n".join(lines) + "\n"


def make(root: Path, crates: list[Crate]) -> str:
    """The file, for these crates and the entries of parts.toml. The same input gives the same bytes."""
    return Notices(root, crates).make()


def differences(there: str, made: str) -> list[str]:
    """Some of the lines only one of the two has."""
    before, after = there.splitlines(), made.splitlines()
    gone, new = set(before) - set(after), set(after) - set(before)
    return [f"- {line}" for line in before if line in gone][:10] + [f"+ {line}" for line in after if line in new][:10]


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--check", action="store_true", help="write nothing, and stop when the file would change")
    args = parser.parse_args(argv)
    try:
        crates = graph(ROOT)
        made = make(ROOT, crates).encode("utf-8")
    except Refused as e:
        print("\n".join(f"refused: {line}" for line in str(e).splitlines()), file=sys.stderr)
        return 1
    except NotMeasured as e:
        print(f"nothing could be checked: {e}", file=sys.stderr)
        return 2
    file = ROOT / FILE
    said = f"{FILE}: {len(made)} bytes"
    if not args.check:
        file.write_bytes(made)
        print(f"{said}, written")
        return 0
    there = file.read_bytes() if file.is_file() else b""
    if there != made:
        print("\n".join([f"refused: {FILE} isn't what the crates and {LIST} give. Run {COMMAND} and commit the file.",
                         *differences(plain(there), made.decode("utf-8"))]), file=sys.stderr)
        return 1
    print(f"{said}, as it should be")
    return 0


if __name__ == "__main__":
    # Into a file or a pipe, Windows would use the system's own encoding, which can't write every sign.
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    sys.exit(main(sys.argv[1:]))
