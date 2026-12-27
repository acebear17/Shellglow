# SPDX-License-Identifier: GPL-3.0-only
import hashlib
import io
import json
import os
import re
import tarfile
import tempfile
import tomllib
import unittest
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

import notices

MIT = """The MIT License (MIT)

Copyright (c) 2020 Ada Example

Permission is hereby granted, free of charge, to any person obtaining a copy of this software, to deal in the Software
without restriction, provided that this notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND.
"""
MIT_TERMS = " ".join(MIT.split()).partition("Ada Example ")[2]  # as a comment can have them, on one line


def kept(path):
    """A text that the repository has in packaging/notices/texts, or from the top when the path starts with a slash."""
    return (notices.ROOT / (path[1:] if path.startswith("/") else f"{notices.KEPT}/{path}")).read_text(encoding="utf-8")


# A real text of each licence the script has words of. The repository has none of MIT-CMU: this one is made up.
TEXTS = {
    "0BSD": kept("adler2/LICENSE-0BSD"),
    "Apache-2.0": kept("apache/LICENSE-2.0.txt"),
    "Bitstream-Vera": kept("/assets/fonts/LICENSE-Hack.txt"),
    "BSD-2-Clause": kept("squashfuse/LICENSE"),
    "BSD-3-Clause": kept("go/LICENSE"),
    "BSL-1.0": kept("boost/LICENSE_1_0.txt"),
    "CC0-1.0": kept("phc-winner-argon2/LICENSE"),
    "GPL-2.0": kept("zstd/COPYING"),
    "GPL-3.0": kept("/LICENSE"),
    "HPND-sell-variant": kept("libxcursor/src/file.c.notice.txt"),
    "IJG": kept("libjpeg-turbo/README.ijg"),
    "ISC": kept("ego-tree/LICENSE"),
    "LGPL-2.1": kept("libfuse/LGPL2.txt"),
    "LLVM-exception": kept("rust/LICENSES/LLVM-exception.txt"),
    "MIT": kept("mimalloc/LICENSE"),
    "MIT-CMU": "Permission to use, copy, modify and distribute this software for any purpose and without fee is hereby granted, "
               "provided\nthat the above copyright notice appear in all copies, and that no name of theirs be used in "
               "advertising or publicity\npertaining to distribution of the software without specific, written permission.\n",
    "MIT-Modern-Variant": kept("harfbuzz/COPYING"),
    "MPL-2.0": kept("mozilla/MPL-2.0.txt"),
    "MS-RL": kept("wix/LICENSE.TXT"),
    "OFL-1.1": kept("/assets/fonts/OFL-FiraCode.txt"),
    "Unicode-3.0": kept("unicode/license.txt"),
    "Unlicense": kept("memchr/UNLICENSE"),
    "Zlib": kept("zlib/LICENSE"),
}
APACHE, LGPL, MPL, UNICODE = (TEXTS[licence] for licence in ("Apache-2.0", "LGPL-2.1", "MPL-2.0", "Unicode-3.0"))
# Texts of other licences and versions, some with nearly all the words of one of these.
OTHERS = {
    "odd": "The Odd License. Do as you like.\n",
    "BSD-1-Clause": TEXTS["BSD-2-Clause"].replace("2. Redistributions in binary form", "2. Those in binary form"),
    "MIT-0": MIT.replace("shall be included in all copies or substantial portions of the Software", "can be left out"),
    "MPL-1.1": MPL.replace("Version 2.0", "Version 1.1").replace("version 2.0", "version 1.1"),
    "the CDDL": MPL.replace("Mozilla Public License", "Common Development and Distribution License"),
    "the GNU AGPL": TEXTS["GPL-3.0"].replace("Version 3, 29 June 2007", "Version 3, 19 November 2007"),
    "the first GNU LGPL": LGPL.replace("Version 2.1, February 1999", "Version 2, June 1991"),
    "the first OFL": TEXTS["OFL-1.1"].replace("Version 1.1", "Version 1.0"),
    "Unicode's before its third": UNICODE.replace("copy of data files", "copy of the Unicode data files"),
    "a list of names": """This is under one of these licences. Their texts are at https://example.org/licences.

BSD Zero Clause License (0BSD), BSD 2-Clause "Simplified" License, BSD 3-Clause "New" or "Revised" License
Apache License, Version 2.0, January 2004, with the LLVM Exceptions to the Apache 2.0 License
Bitstream Vera Font License
Boost Software License - Version 1.0 - August 17th, 2003
CC0 1.0 Universal
GNU GENERAL PUBLIC LICENSE, Version 2, June 1991
GNU GENERAL PUBLIC LICENSE, Version 3, 29 June 2007
GNU LESSER GENERAL PUBLIC LICENSE, Version 2.1, February 1999
Historical Permission Notice and Disclaimer - sell variant (HPND-sell-variant), the Independent JPEG Group License (IJG)
ISC License, The MIT License (MIT), CMU License (MIT-CMU), MIT License Modern Variant (MIT-Modern-Variant), zlib License
Microsoft Reciprocal License (MS-RL)
Mozilla Public License Version 2.0
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
UNICODE LICENSE V3
The Unlicense: this is free and unencumbered software released into the public domain.
""",
}
# What files say that only point to a licence, and the lines that licences want at the top of a source file.
POINTERS = {
    "Apache-2.0": ["""Licensed under the Apache License, Version 2.0 (the "License"); you may not use this file except in
compliance with the License. You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software distributed under the License is distributed on an
"AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
"""],
    "Apache-2.0 WITH LLVM-exception": ["""Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
See https://llvm.org/LICENSE.txt for license information.
"""],
    "BSD-3-Clause": ["Use of this source code is governed by a BSD-style license that can be found in the LICENSE file.\n"],
    "BSL-1.0": ["""Distributed under the Boost Software License, Version 1.0.
(See accompanying file LICENSE_1_0.txt or copy at http://www.boost.org/LICENSE_1_0.txt)
"""],
    "CC0-1.0": ["""To the extent possible under law, the author(s) have dedicated all copyright and related and neighboring rights
to this software to the public domain worldwide. This software is distributed without any warranty. You should have
received a copy of the CC0 Public Domain Dedication along with this software. If not, see
<http://creativecommons.org/publicdomain/zero/1.0/>.
"""],
    "GPL-3.0-only": ["""This program is free software: you can redistribute it and/or modify it under the terms of the GNU
General Public License as published by the Free Software Foundation, version 3. This program is distributed in the hope
that it will be useful, but WITHOUT ANY WARRANTY. You should have received a copy of the GNU General Public License along
with this program. If not, see <https://www.gnu.org/licenses/>.
"""],
    "MIT": ["Licensed under the MIT license: https://opensource.org/license/mit\n",
            "Permission is hereby granted, free of charge, to any person obtaining a copy of this software. See LICENSE.\n"],
    "MPL-2.0": ["This covered software is distributed under the Mozilla Public License Version 2.0. See "
                "https://mozilla.org/MPL/2.0/ for the terms.\n",
                "This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was "
                "not\ndistributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.\n"],
    "OFL-1.1": ["This Font Software is licensed under the SIL Open Font License, Version 1.1. This license is available with a "
                "FAQ at:\nhttps://openfontlicense.org\n"],
    "Zlib": ["For conditions of distribution and use, see copyright notice in zlib.h\n"],
}
POINTER = "This crate is licensed under the terms named in Cargo.toml. See https://example.org/licence for the text.\n"
QUEUE = """/* Copyright (c) 2010-2011 Dmitry Example. All rights reserved.
 * Redistribution and use in source and binary forms, with or without modification, are permitted. */

//! A queue.
pub struct Queue;
"""
WINDOWS = ("x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc")
LINUX = ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu")
MACOS = ("aarch64-apple-darwin", "x86_64-apple-darwin")
COMMIT = "0123456789abcdef0123456789abcdef01234567"


def toml(value):
    """A value as parts.toml has it."""
    if isinstance(value, dict):
        return "{" + ", ".join(f"{k} = {toml(v)}" for k, v in value.items()) + "}"
    if isinstance(value, list):
        return "[" + ", ".join(map(toml, value)) + "]"
    return json.dumps(value, ensure_ascii=False)


class MadeUp(unittest.TestCase):
    """A made-up workspace, its crates packed as crates.io packs them."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / "repo"
        self.write("Cargo.toml", '[workspace.package]\nversion = "0.4.0"\n')
        self.write("deny.toml", f"[graph]\ntargets = {json.dumps(WINDOWS + LINUX + MACOS)}\n")
        self.write("packaging/notices/parts.toml", "")
        self.crates = []

    def write(self, path, text):
        path = self.root / path
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(text if isinstance(text, bytes) else text.encode("utf-8"))

    def entry(self, text):
        path = self.root / "packaging/notices/parts.toml"
        path.write_bytes(path.read_bytes() + text.encode("utf-8") + b"\n")

    def row(self, table, row):
        self.entry(f"[[{table}]]\n" + "\n".join(f"{key} = {toml(value)}" for key, value in row.items()))

    def crate(self, name, files, version="1.0.0", licence="MIT", linked=WINDOWS + LINUX + MACOS, building=(),
              source=notices.CRATES_IO, commit=COMMIT, features=(), offers=()):
        """Packs a made-up crate, and adds what cargo would say about it: `features` are on, and `offers` could be too."""
        files = {".cargo_vcs_info.json": json.dumps({"git": {"sha1": commit}}), "src/lib.rs": "//! Made up.\n", **files}
        buffer = io.BytesIO()
        with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
            for path, text in files.items():
                data = text if isinstance(text, bytes) else text.encode("utf-8")
                member = tarfile.TarInfo(f"{name}-{version}/{path}")
                member.size = len(data)
                archive.addfile(member, io.BytesIO(data))
        path = Path(self.temp.name) / "registry/cache/made-up" / f"{name}-{version}.crate"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(buffer.getvalue())
        crate = notices.Crate(name, version, licence, ("Ada Example",), source, path,
                              hashlib.sha256(buffer.getvalue()).hexdigest(), frozenset(linked), frozenset(building),
                              frozenset((target, feature) for target in linked or building for feature in features),
                              frozenset(features) | frozenset(offers))
        self.crates.append(crate)
        return crate

    def make(self):
        return notices.make(self.root, self.crates)

    def refused(self, pattern):
        with self.assertRaisesRegex(notices.Refused, pattern):
            self.make()

    def notes(self, text):
        return text.split("\nNOTES\n")[1].split("\nTEXTS\n")[0]


class Crates(MadeUp):
    def test_a_linked_crate_without_a_text_stops_it(self):
        self.crate("bare", {})
        self.refused(r"bare 1\.0\.0: .*MIT")
        # The same crate with an entry passes.
        self.write("packaging/notices/texts/bare/LICENSE", MIT)
        self.entry(f"""[[crate]]
            crates = ["bare@1.0.0"]
            source = "https://example.org/bare"
            commit = "{COMMIT}"
            texts = ["bare/LICENSE"]""")
        text = self.make()
        self.assertIn("bare 1.0.0", text)
        self.assertIn("Copyright (c) 2020 Ada Example", text)
        self.assertIn(f"https://example.org/bare at {COMMIT}", text)

    def test_licence_files_below_the_top_folder_are_read(self):
        self.crate("tables", {"LICENSE-MIT": MIT, "src/unicode_tables/LICENSE-UNICODE": UNICODE})
        text = self.make()
        self.assertIn("src/unicode_tables/LICENSE-UNICODE", text)
        self.assertIn("\nCopyright © 1991-", text)

    def test_a_holder_named_only_in_a_source_file_is_named(self):
        self.crate("channel", {"LICENSE": MIT, "src/mpsc/queue.rs": QUEUE, "tests/queue.rs": QUEUE.replace("Dmitry", "Tess")})
        text = self.make()
        self.assertIn("src/mpsc/queue.rs", text)
        self.assertIn("Copyright (c) 2010-2011 Dmitry Example. All rights reserved.", text)
        self.assertIn("Redistribution and use in source and binary forms", text)
        self.assertNotIn("Tess", text, "a test isn't in the programs")
        self.assertNotIn("A queue.", text)

    def test_a_notice_is_found_however_it_is_written(self):
        for path, source, said in [
                ("a.rs", "// Copyright 2020 Ida Example\n// Be fair.\nfn a() {}\n", "Copyright 2020 Ida Example\nBe fair."),
                ("a.rs", "    //! © Ida Example\n", "© Ida Example"),
                ("a.rs", "// Copyright the Ida Example Authors\n", "Copyright the Ida Example Authors"),
                ("a.rs", "// Copyright\t2020 Ida Example\n", "Copyright\t2020 Ida Example"),
                ("a.rs", "// Copyright\n// 2020 Ida Example\n", "Copyright\n2020 Ida Example"),
                ("a.h", "/*\n * Copyright by\n *   Ida Example\n */\n", "Copyright by\n  Ida Example"),
                ("a.rs", "// Copyright, 2020 Ida Example\n", "Copyright, 2020 Ida Example"),
                ("a.rs", "// Copyright - 2020 Ida Example\n", "Copyright - 2020 Ida Example"),
                ("a.rs", "// Copyright – Ida Example\n", "Copyright – Ida Example"),
                ("a.rs", "// Copyright — Ida Example\n", "Copyright — Ida Example"),
                ("a.h", "/**\n * (C) 2001-2006 Ida Example\n */\nint a;\n", "(C) 2001-2006 Ida Example"),
                ("a.pl", "#!/usr/bin/perl\n\n## Copyright: 2020 Ida Example\n", "Copyright: 2020 Ida Example"),
                ("a.inc", "int a;\n; copyright (c) Ida Example\n", "copyright (c) Ida Example"),
                ("a.lua", "-- Copyright by Ida Example\nreturn 1\n", "Copyright by Ida Example"),
                ("a.xml", "<x><!-- SPDX-FileCopyrightText: Ida Example --></x>\n", "SPDX-FileCopyrightText: Ida Example"),
                ("a.xml", "<x><!-- Copyright 2020 Ida Example --!></x>\n", "Copyright 2020 Ida Example"),
                ("a.xml", "<copyright><![CDATA[\n  Copyright © Ida Example\n]]></copyright>\n", "Copyright © Ida Example")]:
            self.crates.clear()
            self.crate("written", {"LICENSE": MIT, f"src/{path}": source})
            with self.subTest(source):
                self.assertRegex(self.make(), rf"(?m)^=+ [0-9a-f]{{8}} =+\n\n{re.escape(said)}$\n\n?(?:=|\Z)")

    def test_a_sentence_about_copyright_is_not_a_notice(self):
        for sentence in ("The above copyright notice shall stay.", "BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS",
                         "Either (a), (b) or (c) is true.", "Copyright and licence: see above.", "See copyright law.",
                         "It is about copyright, and no more.", "Copyright - see the file.", "See the copyright\n// notices."):
            self.crates.clear()
            self.crate("spoken", {"LICENSE": MIT, "src/a.rs": f"// © Ida Example\n\n// {sentence}\n"})
            with self.subTest(sentence):
                self.assertNotIn(sentence, self.make())

    def test_source_code_about_licences_is_source_code(self):
        for path in "src/licenses/mod.rs", "src/license.cxx":
            self.crates.clear()
            self.write(notices.LIST, "")
            if notices.FOREIGN.search(path):
                self.row("carries", {"crate": "chooser", "where": ["src/"], "what": "Its own."})
            self.crate("chooser", {"LICENSE": MIT, path: "// Copyright 2020 Ida Example\nint choose;\n"})
            with self.subTest(path):
                text = self.make()
                self.assertIn("Copyright 2020 Ida Example\n", text)
                self.assertNotIn("int choose", text)

    def test_a_holder_named_only_in_a_table_is_named(self):
        table = "# Copyright 2002-2019 Tab Example\n# All rights reserved.\n\nA;0041\n"
        self.crate("glyphs", {"LICENSE": MIT, "data/names.txt": table})
        text = self.make()
        self.assertIn("Copyright 2002-2019 Tab Example\nAll rights reserved.\n", text)
        self.assertNotIn("0041", text)

    def test_a_holder_named_only_in_the_readme_is_named(self):
        self.crate("fast", {"LICENSE": MIT, "README.md": "# Fast\n\nIt is fast.\n\n## License\n\nThe MIT License.\n"
                                                         "Copyright (c) 2014 Cleo Example.\n\nIt was tested.\n"})
        text = self.make()
        self.assertIn("The MIT License.\nCopyright (c) 2014 Cleo Example.\n", text)
        self.assertNotIn("It is fast.", text)
        self.assertNotIn("It was tested.", text)

    def test_a_holder_named_in_any_other_text_is_named(self):
        said = "Copyright (c) 2014 Cleo Example."
        for path, text in [("tools/tables.py", f"# {said}\nimport sys\n"), ("tools/tables.py", f'"""{said}"""\n\nimport sys\n'),
                           ("data/names.json", f'{{"notice": "{said}"}}\n'), ("data/names.txt", f"{said}\n\nA;0041\n"),
                           ("data/names", f"{said}\n"), ("LICENSE.html", f"<p>{said}</p>\n"), ("src/a.h.in", f"/* {said} */\n"),
                           ("CHANGELOG.md", f"# 1.0.0\n\nIt is fast.\n\n{said}\n")]:
            self.crates.clear()
            self.crate("tables", {"LICENSE": MIT, path: text})
            with self.subTest(path, text=text):
                made = self.make()
                self.assertIn(said, made)
                self.assertRegex(made, rf"(?m)^    [0-9a-f]{{8}}  {re.escape(path)}$")
                for other in ("import sys", "0041", "It is fast."):
                    self.assertNotIn(other, made)

    def test_a_holder_in_a_comment_of_another_text_is_named_once(self):
        self.crate("tables", {"LICENSE": MIT, "tables.py": "# Copyright 2014 Cleo Example.\nimport sys\n"})
        self.assertEqual(self.make().count("Cleo"), 1)

    def test_settings_of_tools_are_not_read(self):
        """They are the only files that nothing is said about, with the folders that aren't compiled."""
        odd = "# Copyright 2014 Cleo Example. Under the GPL.\n"
        self.crate("fine", {"LICENSE": MIT, **{path: odd for path in (
            "Cargo.toml", "Cargo.toml.orig", "Cargo.lock", "deny.toml", ".gitignore", ".cargo/config", ".travis.yml", "ci.yaml",
            "tests/a.py", "examples/a.json")}})
        self.assertNotIn("Cleo", self.make())

    def test_files_with_terms_or_names_are_read_whatever_they_are_called(self):
        for path in ("ACKNOWLEDGEMENTS.md", "acknowledgments.txt", "AUTHORS", "CONTRIBUTORS.md", "Credits", "ATTRIBUTION.txt",
                     "NOTICE", "PATENTS", "src/third_party.md", "REUSE.toml", ".reuse/dep5", "COPYRIGHT", "COPYING.LIB",
                     "UNLICENSE", "LICENSES/Odd.txt", "src/font.ttf.license"):
            self.crates.clear()
            self.crate("curve", {"LICENSE": MIT, path: "Parts of it are\nCopyright 2012 The Go Example Authors.\n"})
            with self.subTest(path):
                text = self.make()
                self.assertIn("Copyright 2012 The Go Example Authors.", text)
                self.assertRegex(text, rf"(?m)^    [0-9a-f]{{8}}  {re.escape(path)}$")

    def test_a_pointer_to_a_licence_is_not_its_text(self):
        # Neither of one the script knows, nor of another, nor of one that no manifest names.
        for licence, missing in [("MIT", "MIT"), ("NCSA", "NCSA"), ("MIT OR BSD-1-Clause", "BSD-1-Clause"),
                                 ("BSD-1-Clause AND MIT", "BSD-1-Clause"), ("LicenseRef-Own", "LicenseRef-Own"),
                                 ("GPL-2.0-only WITH Classpath-exception-2.0", "Classpath-exception-2.0"), ("", "manifest")]:
            for pointer in (POINTER, OTHERS["a list of names"]):
                self.crates.clear()
                self.crate("pointer", {"LICENSE.txt": pointer}, licence=licence)
                with self.subTest(licence, pointer=pointer[:40]):
                    self.refused(rf"^pointer 1\.0\.0: has no text of its licence, .*{re.escape(missing)}")

    def test_a_pointer_that_names_the_licence_is_not_its_text_wherever_it_stands(self):
        """In the crate, in what is kept for the crate, and in what is kept for a part."""
        kept = self.root / notices.KEPT / "short/LICENSE"
        where = {"source": "https://example.org/short", "commit": COMMIT, "texts": ["short/LICENSE"]}
        entry = {"crates": ["short@1.0.0"], **where}
        part = {"name": "Short", "copyright": [], **where,
                "read": [{"crate": "short", "file": "src/lib.rs", "pattern": "Made up"}]}
        pointers = [(licence, text) for licence, texts in POINTERS.items() for text in texts]
        for licence, text in [*pointers, ("MPL-2.0", MPL), ("Apache-2.0", APACHE)]:
            named = re.escape(licence)
            for files, own, row, says in [
                    ({"LICENSE": text}, licence, None, rf"^short 1\.0\.0: has no text of its licence, {named}: "),
                    ({}, licence, ("crate", entry), rf"^short@1\.0\.0: its entry has no text of {named}, and doesn't say why$"),
                    ({"LICENSE": MIT}, "MIT", ("part", part | {"licence": licence}),
                     rf"^Short: has no text of its licence, {named}$")]:
                self.crates.clear()
                self.write(notices.LIST, "")
                kept.unlink(missing_ok=True)
                if row:
                    self.write(f"{notices.KEPT}/short/LICENSE", text)
                    self.row(*row)
                self.crate("short", files, licence=own)
                with self.subTest(licence, text=text[:60], kept_for=row and row[0]):
                    if (licence, text) in pointers:
                        self.refused(says)
                    else:
                        self.make()

    def test_each_side_of_an_and_needs_its_text_and_one_side_of_an_or(self):
        self.crate("either", {"LICENSE-MIT": MIT}, licence="Apache-2.0 OR MIT")
        self.crate("slash", {"LICENSE-MIT": MIT}, licence="MIT/Apache-2.0")
        self.make()
        self.crate("both", {"LICENSE-MIT": MIT}, licence="(MIT OR Apache-2.0) AND Unicode-3.0")
        self.refused(r"both 1\.0\.0: .*Unicode-3\.0")

    def test_words_that_are_no_licence_expression_stop_it(self):
        # None of them is passed over: it can be the name of a licence that nobody has looked for.
        for licence in ("MIT Apache-2.0", "MIT OR", "(MIT", "MIT)", "()", "AND", "MIT AND OR ISC", "MIT And ISC", "MIT, ISC",
                        "MIT, with files under curl", "MIT, with parts under example-1.0", "MIT; see LICENSE", "See LICENSE",
                        # An exception stands after WITH, and nothing else does.
                        "MIT WITH", "LLVM-exception", "MIT AND LLVM-exception", "Apache-2.0 WITH MIT",
                        "MIT WITH (LLVM-exception)"):
            self.crates.clear()
            self.crate("free", {"LICENSE": MIT}, licence=licence)
            with self.subTest(licence):
                self.refused(rf"free 1\.0\.0: '{re.escape(licence)}'")

    def test_every_name_in_a_licence_expression_counts(self):
        """In capitals or small letters, and whether the script knows it or not."""
        texts = [MIT, LGPL, APACHE]
        for licence in ("mit", "MIT OR curl", "curl or mit", "mit/curl", "MIT OR (curl AND example-1.0)", "LGPL-2.1", "LGPL-2.1+",
                        "LGPL-2.1-only", "lgpl-2.1-or-later", "(MIT AND apache-2.0) OR curl", "Apache-2.0 AND (ISC OR MIT)"):
            with self.subTest(licence):
                self.assertEqual(notices.lacks("a crate", licence, texts), "")
        for licence in ("ISC", "MIT AND ISC", "mit and isc", "MIT AND (ISC OR Zlib)", "Apache-2.0 WITH LLVM-exception",
                        "GPL-2.0-only"):
            with self.subTest(licence):
                self.assertEqual(notices.lacks("a crate", licence, texts), licence)
        for licence, unknown in [("curl", "curl"), ("example-1.0", "example-1.0"), ("mit and curl", "curl"),
                                 ("(MIT OR ISC) AND curl", "curl"), ("curl AND example-1.0", "curl, example-1.0"),
                                 ("Apache-2.0 WITH curl-exception", "curl-exception"),
                                 # Only the GNU licences have the endings.
                                 ("MIT-only", "MIT-only"), ("MIT-or-later", "MIT-or-later"), ("Apache-2.0+", "Apache-2.0+")]:
            with self.subTest(licence):
                self.assertEqual(notices.lacks("a crate", licence, texts), f"{licence} ({notices.HINT} {unknown})")
        # An exception is there with the text of the licence and with its own.
        licence, exception = "Apache-2.0 WITH LLVM-exception", TEXTS["LLVM-exception"]
        self.assertEqual(notices.lacks("a crate", licence, [exception]), licence)
        self.assertEqual(notices.lacks("a crate", licence, [APACHE, exception]), "")

    def test_no_text_is_taken_for_a_licence_the_script_has_no_words_of(self):
        # Not even the right one: nobody has looked at it. The message says what to do.
        for text in (OTHERS["odd"], POINTER, MIT):
            self.crates.clear()
            self.crate("odd", {"LICENSE": text}, licence="Odd-1.0")
            with self.subTest(text):
                self.refused(r"^odd 1\.0\.0: has no text of its licence, Odd-1\.0 "
                             r"\(KNOWN in notices\.py has no words of Odd-1\.0\): ")
        # Once somebody has, a text with these words will do. A pointer still doesn't.
        with patch.dict(notices.KNOWN, {"Odd-1.0": ["do as you like"]}):
            for text in (POINTER, MIT, OTHERS["odd"]):
                self.crates.clear()
                self.crate("odd", {"LICENSE": text}, licence="Odd-1.0")
                if text != OTHERS["odd"]:
                    self.refused(r"^odd 1\.0\.0: has no text of its licence, Odd-1\.0: ")
            self.assertIn("Do as you like.", self.make())

    def test_a_text_kept_for_a_crate_that_only_points_to_it_is_the_text(self):
        entry = f"""[[crate]]
            crates = ["odd@1.0.0"]
            source = "https://example.org/odd"
            commit = "{COMMIT}"
            texts = ["odd/LICENSE"]"""
        self.entry(entry)
        self.crate("odd", {"LICENSE": POINTER}, licence="Odd-1.0")
        self.write("packaging/notices/texts/odd/LICENSE", OTHERS["odd"])
        self.refused(r"^odd@1\.0\.0: its entry has no text of Odd-1\.0 \(KNOWN [^\n]*\), and doesn't say why$")
        with patch.dict(notices.KNOWN, {"Odd-1.0": ["do as you like"]}):
            self.assertIn("Do as you like.", self.make())
            self.write("packaging/notices/texts/odd/LICENSE", OTHERS["a list of names"])
            self.refused(r"^odd@1\.0\.0: its entry has no text of Odd-1\.0, and doesn't say why$")
        # What can't be found is said to be missing, and the notes say what there is.
        self.write("packaging/notices/parts.toml", f'{entry}\nmissing = "Its repository only points to it."')
        self.assertIn(f"odd@1.0.0, from https://example.org/odd at {COMMIT}: Its repository only points to it.",
                      notices.flat(self.notes(self.make())))

    def taken_for(self, *texts):
        """The licences that these texts are taken for."""
        return {name for name in notices.KNOWN if not (
            notices.lacks("a crate", f"MIT WITH {name}", [MIT, *texts]) if name.endswith("-exception")
            else notices.lacks("a crate", name, [*texts]))}

    def test_a_licence_is_known_by_its_own_words(self):
        self.assertEqual(TEXTS.keys(), notices.KNOWN.keys())
        # The text of BSD-3-Clause is that of BSD-2-Clause and a sentence more, and two of the files have two texts.
        more = {"BSD-3-Clause": {"BSD-2-Clause"}, "Bitstream-Vera": {"MIT"}, "CC0-1.0": {"Apache-2.0"}}
        for licence, text in TEXTS.items():
            with self.subTest(licence):
                self.assertEqual(self.taken_for(text), {licence} | more.get(licence, set()))
        for name, text in [*OTHERS.items(), *((name, text) for name, texts in POINTERS.items() for text in texts)]:
            with self.subTest(name, text=text[:60]):
                self.assertEqual(self.taken_for(text), set())

    def test_no_sentence_alone_is_the_text_of_a_licence(self):
        for licence, sentences in notices.KNOWN.items():
            words = " ".join(re.findall(r"[a-z0-9.]+", TEXTS[licence].lower()))
            with self.subTest(licence):
                self.assertGreater(len(sentences), 1)
                self.assertIn(licence, self.taken_for(words))
                self.assertNotIn(licence, self.taken_for(*sentences), "they have to be in one text")
            for sentence in sentences:
                with self.subTest(licence, without=sentence):
                    self.assertNotIn(licence, self.taken_for(words.replace(sentence, "")))

    def test_the_text_of_a_gnu_licence_is_the_same_with_and_without_later_versions(self):
        for licence in ("LGPL-2.1-only", "LGPL-2.1-or-later", "LGPL-2.1"):
            with self.subTest(licence):
                self.assertEqual(notices.lacks("a crate", licence, [MIT, LGPL]), "")
                self.assertEqual(notices.lacks("a crate", licence, [MIT, OTHERS["a list of names"]]), licence)

    def test_a_list_of_names_is_not_the_text_of_a_licence(self):
        for licence, pattern in [("Odd-1.0", r"odd 1\.0\.0: .*Odd-1\.0"), ("", r"odd 1\.0\.0: .*manifest")]:
            self.crates.clear()
            self.crate("odd", {"AUTHORS": "Ada Example\n", ".reuse/dep5": "License: Odd-1.0\n"}, licence=licence)
            with self.subTest(licence):
                self.refused(pattern)

    def test_somebody_elses_text_in_a_crate_is_not_the_text_of_its_own_licence(self):
        for path in ("src/spin/LICENSE", "LICENSE-THIRD-PARTY", "ACKNOWLEDGEMENTS.md"):
            self.crates.clear()
            self.crate("holds", {path: MIT})
            with self.subTest(path):
                self.refused(r"holds 1\.0\.0: .*MIT")
        self.crates.clear()
        self.crate("holds", {"LICENSES/MIT.txt": MIT})
        self.make()

    def test_an_mpl_crate_needs_the_address_of_its_source(self):
        self.crate("serial", {"LICENSE": MPL}, licence="MPL-2.0", source="registry+https://example.org/index")
        self.refused(r"serial 1\.0\.0: .*address of its source")
        self.crates.clear()
        self.crate("serial", {"LICENSE": MPL}, licence="MPL-2.0")
        self.assertIn("https://static.crates.io/crates/serial/serial-1.0.0.crate", self.make())

    def test_an_archive_that_is_not_the_one_in_the_lock_file_stops_it(self):
        crate = self.crate("swapped", {"LICENSE": MIT})
        crate.archive.write_bytes(crate.archive.read_bytes() + b"\0")
        self.refused(r"swapped 1\.0\.0: .*Cargo\.lock")

    def test_what_is_missing_is_in_the_notes_as_long_as_it_is_missing(self):
        self.crate("none", {})
        self.entry(f"""[[crate]]
            crates = ["none@1.0.0"]
            source = "https://example.org/none"
            commit = "{COMMIT}"
            missing = "Its repository has no licence file." """)
        text = self.make()
        self.assertIn("Its repository has no licence file.", notices.flat(self.notes(text)))
        self.crates.clear()
        self.crate("none", {"LICENSE": MIT})
        self.refused(r"none@1\.0\.0: .*itself")

    def test_the_systems_of_a_crate_are_named(self):
        self.crate("everywhere", {"LICENSE": MIT})
        self.crate("desk", {"LICENSE": MIT}, linked=LINUX + MACOS)
        self.crate("arm", {"LICENSE": MIT}, linked=WINDOWS[1:])
        text = self.make()
        self.assertRegex(text, r"(?m)^everywhere 1\.0\.0 .*: Windows, Linux, macOS$")
        self.assertRegex(text, r"(?m)^desk 1\.0\.0 .*: Linux, macOS$")
        self.assertRegex(text, r"(?m)^arm 1\.0\.0 .*: Windows on ARM64$")

    def test_a_system_without_a_name_stops_it(self):
        self.crate("fine", {"LICENSE": MIT})
        self.write("deny.toml", '[graph]\ntargets = ["x86_64-unknown-freebsd"]\n')
        self.refused("freebsd")

    def test_each_text_is_there_once(self):
        self.crate("one", {"LICENSE": MIT, "src/a.rs": QUEUE})
        self.crate("two", {"LICENSE": MIT.replace("\n", "\r\n"), "src/b.rs": QUEUE.replace(" * ", " *  ")})
        text = self.make()
        self.assertEqual(text.count("Copyright (c) 2020 Ada Example"), 1)
        self.assertEqual(text.count("Dmitry Example"), 1)

    def test_a_text_is_laid_out_as_most_crates_have_it(self):
        self.crate("a", {"LICENSE": MIT.replace("\n\n", "\n")})
        self.crate("b", {"LICENSE": MIT})
        self.crate("c", {"LICENSE": MIT})
        self.assertIn("Copyright (c) 2020 Ada Example\n\nPermission is", self.make())

    def test_two_texts_never_share_a_label(self):
        # The SHA-256 of both starts with the same eight signs.
        for name, number in [("one", 12712), ("two", 46738)]:
            self.crate(name, {"LICENSE": MIT, "src/a.rs": f"// Copyright {number} Ida Example\n"})
        self.refused("cc24b818")

    def test_a_crate_with_more_than_rust_in_it_has_to_be_named(self):
        self.crate("zip-sys", {"LICENSE": MIT, "zip/zip.c": "int zip;\n"})
        self.refused(r"zip-sys 1\.0\.0: .*zip/zip\.c")
        self.entry('[[carries]]\ncrate = "zip-sys"\nwhere = ["zip/"]\nwhat = "Zip, a part of its own."')
        self.make()

    def test_what_is_no_text_has_to_be_named_whatever_it_is_called(self):
        for path, data in [("src/words.dfa", b"\1\0\0\0"), ("src/fonts.ttc", b"ttcf\0\2"), ("src/key.der", b"\x30\x82\x01"),
                           ("data/words", b"\xff\xfe\xfd"), ("data/words.txt", "© Ida Example\n".encode("utf-16")),
                           ("tables.py", "# © Ida Example\n".encode("utf-16")), ("LICENSE.html", b"\xff\xfe\xfd")]:
            self.crates.clear()
            self.write(notices.LIST, "")
            self.crate("words", {"LICENSE": MIT, path: data})
            with self.subTest(path):
                self.refused(rf"^words 1\.0\.0: carries {re.escape(path)}: .*parts\.toml has to say what that is$")
                self.row("carries", {"crate": "words", "where": [path], "what": "Its own tables."})
                self.make()

    def test_a_file_that_is_no_text_is_not_passed_over_under_the_name_of_one(self):
        for path, data in [("src/a.h", "// © Ida Example\n".encode("utf-16")), ("README.md", "© Ida Example\n".encode("utf-16")),
                           ("src/a.rs", "// Copyright 2020 Ida Example\n".encode("utf-16-le")), ("src/a.js", b"\0\1\2\3"),
                           ("src/a.inc", b"\xff\xfe\xfd"), ("NOTICE", "Copyright 2020 Ida Example\n".encode("utf-16-le"))]:
            self.crates.clear()
            self.write(notices.LIST, "")
            self.crate("words", {"LICENSE": MIT, path: data})
            with self.subTest(path):
                asked = (rf"^words 1\.0\.0: {re.escape(path)} isn't (?:UTF-8|a text): "
                         r".*parts\.toml can only leave it out, with \[\[left-out\]\] and the reason$")
                self.refused(asked)
                # Nobody has read it, so it isn't enough to say what it is.
                self.row("carries", {"crate": "words", "where": [path], "what": "Its own words."})
                self.refused(asked)
                self.write(notices.LIST, "")
                self.row("left-out", {"crates": ["words"], "files": [path], "why": "It is in another encoding."})
                self.make()

    def test_a_licence_file_that_is_no_text_can_be_left_out_of_a_build_tool_too(self):
        self.crate("tool", {"NOTICE": b"By Ida Example\x1a"}, linked=(), building=LINUX)
        self.refused(r"^tool 1\.0\.0: NOTICE isn't a text: ")
        self.row("left-out", {"crates": ["tool"], "files": ["NOTICE"], "why": "It ends with a sign of DOS."})
        text = self.make()
        self.assertIn("\nLEFT OUT\n--------\n\nNothing.\n", text, "it isn't in the programs")
        self.write(notices.LIST, "")
        self.crate("words", {"LICENSE": MIT, "NOTICE": b"By Ida Example\x1a", "CREDITS": "Ben Example\n"})
        self.row("left-out", {"crates": ["tool", "words"], "files": ["NOTICE"], "why": "It ends with a sign of DOS."})
        self.assertIn("\nNOTICE of words\n    It ends with a sign of DOS.\n", self.make())
        self.row("left-out", {"crates": ["tool", "words"], "files": ["CREDITS"], "why": "It is old."})
        self.refused(r"^tool: has no CREDITS to leave out$")

    def test_source_code_is_read_however_its_ending_is_written(self):
        for path in "a.c", "a.C", "a.cxx", "a.CPP", "a.S", "a.ASM", "a.svg", "a.SVG", "a.PL", "a.RS":
            self.crates.clear()
            self.write(notices.LIST, "")
            if notices.FOREIGN.search(path):
                self.row("carries", {"crate": "loud", "where": ["src/"], "what": "Its own."})
            self.crate("loud", {"LICENSE": MIT, f"src/{path}": "<!-- Copyright 2020 Ida Example -->\nint a; © no holder\n"})
            with self.subTest(path):
                text = self.make()
                self.assertIn("Copyright 2020 Ida Example\n", text)
                self.assertNotIn("no holder", text)

    def test_something_new_in_such_a_crate_stops_it(self):
        self.entry('[[carries]]\ncrate = "zip-sys"\nwhere = ["zip/"]\nwhat = "Zip, a part of its own."')
        self.crate("zip-sys", {"LICENSE": MIT, "zip/zip.c": "int zip;\n", "crc/crc.c": "int crc;\n"}, version="1.1.0")
        self.refused(r"zip-sys 1\.1\.0: .*crc/crc\.c")
        self.crates.clear()
        self.crate("zip-sys", {"LICENSE": MIT}, version="1.2.0")
        self.refused(r"zip-sys: .*zip/")

    def test_a_build_tool_that_puts_something_in_the_programs_is_read_like_a_linked_crate(self):
        lua = "/* Copyright (C) 1994-2026 Lua.org, PUC-Rio. */\nint lua;\n"
        files = {"LICENSE": MIT, "lua-5.4/lua.h": lua, "lua-5.4/lua.c": lua, "lua-5.1/lua.c": lua.replace("2026", "2012")}
        self.crate("lua-src", files, linked=(), building=LINUX)
        self.refused(r"lua-src 1\.0\.0: .*lua-5\.\d/lua\.c")
        self.write("build.toml", 'lua = "5.4"\n')
        self.row("carries", {"crate": "lua-src", "where": ["lua-"], "what": "Lua.", "folders": ["lua-{}/"], "part": "Lua",
                             "built": [{"file": "build.toml", "pattern": 'lua = "(.+)"'}]})
        self.write(f"{notices.KEPT}/lua/LICENSE", MIT)
        self.row("part", {"name": "Lua", "licence": "MIT", "source": "https://example.org/lua", "texts": ["lua/LICENSE"],
                          "copyright": ["Copyright (C) 1994-2026 Lua.org, PUC-Rio."],
                          "read": [{"crate": "lua-src", "file": "lua-5.4/lua.h", "pattern": "int lua"}]})
        text = self.make()
        self.assertRegex(text, r"(?m)^lua-src 1\.0\.0 .*: Linux$")
        self.assertIn("Copyright (C) 1994-2026 Lua.org, PUC-Rio.", text)
        self.assertNotIn("1994-2012", text)

    def test_what_is_left_out_of_a_crate_that_a_step_reads_is_left_out_there_too(self):
        """`built` reads the archive of the crate that says which folder is compiled, for a second time."""
        for data in "By Ida Example\n".encode("utf-16"), b"By Ida Example\x1a":
            for left in "ways", "ways@1.0.0":
                self.crates.clear()
                self.write(notices.LIST, "")
                self.crate("ways", {"LICENSE": MIT, "NOTICE": data, "src/ways.rs": 'const TABLES: &str = "5";\n'})
                self.crate("tool", {"tables-5/a.c": "int a;\n"}, linked=(), building=LINUX)
                self.row("carries", {"crate": "tool", "where": ["tables-"], "what": "Tables.",
                                     "built": [{"crate": "ways", "file": "src/ways.rs", "pattern": 'TABLES: &str = "(.+)"'}]})
                with self.subTest(data=data, left=left):
                    self.refused(r"^ways 1\.0\.0: NOTICE isn't (?:UTF-8|a text): ")
                    self.row("left-out", {"crates": [left], "files": ["NOTICE"], "why": "Nobody can read it."})
                    self.assertIn(f"\nNOTICE of {left}\n    Nobody can read it.\n", self.make())

    def test_a_build_tool_that_puts_nothing_in_the_programs_is_not_named(self):
        self.crate("tool", {}, linked=(), building=LINUX)
        self.assertNotIn("tool 1.0.0", self.make())


class Choices(MadeUp):
    """What the build chooses decides whose work is compiled. The entries are the repository's own; the crates are made up,
    with the lines of the real ones that these entries read."""

    def own(self, table, key, name, **changes):
        """Takes over an entry of the repository's list, and its texts."""
        row = next(row for row in notices.load(notices.ROOT)[table] if row[key] == name) | changes
        for text in row.get("texts", []):
            self.write(f"{notices.KEPT}/{text}", (notices.ROOT / notices.KEPT / text).read_bytes())
        self.row(table, row)
        return row

    def lua(self, *features):
        """mlua-sys with these features, and the versions of Lua it can compile."""
        self.write(notices.LIST, "")
        self.crates.clear()
        self.own("carries", "crate", "lua-src")
        part = self.own("part", "name", "Lua")
        versions = {"Lua55": "lua-5.5.1", "Lua54": f"lua-{part['version']}", "Lua53": "lua-5.3.6", "Lua51": "lua-5.1.5"}
        script = [f'    #[cfg(feature = "{version.lower()}")]\n'
                  f'    let artifacts = lua_src::Build::new().build(lua_src::{version});\n' for version in versions]
        script.append('    #[cfg(feature = "luajit")]\n    let artifacts = luajit_src::Build::new()\n        .build();\n')
        self.crate("mlua-sys", {"LICENSE": MIT, "build/find_vendored.rs": "\n".join(script)},
                   features=("lua-src", "luajit-src", "vendored", *features))
        source = [f'            {version} => "{folder}",\n' for version, folder in versions.items()]
        library = [f'            {version} => "lua5.{version[-1]}",\n' for version in versions]
        files = {"LICENSE": MIT, "src/lib.rs": "".join(source + library)}
        for version, folder in versions.items():
            numbers = "".join(f'#define LUA_VERSION_{name} "{number}"\n'
                              for name, number in zip(("MAJOR", "MINOR", "RELEASE"), folder[4:].split(".")))
            holder = part["copyright"][0] if version == "Lua54" else f"Copyright (C) 1994 {version}.org"
            files[f"{folder}/lua.h"] = f"{numbers}/*\n* {holder}\n*\n* {MIT_TERMS}\n*/\n"
            files[f"{folder}/lua.c"] = "int lua;\n"
        self.crate("lua-src", files, linked=(), building=WINDOWS + LINUX + MACOS)

    def test_the_lua_that_is_named_is_the_one_a_feature_chooses(self):
        self.lua("lua54")
        text = self.make()
        self.assertRegex(text, r"(?m)^Lua 5\.4\.\d+ \(MIT\): Windows, Linux, macOS$")
        for other in ("Lua55.org", "Lua53.org", "Lua51.org"):
            self.assertNotIn(other, text)
        for features, says in [(["lua53"], r"lua-5\.3\.6/"), (["lua55"], r"lua-5\.5\.1/"), (["lua51"], r"lua-5\.1\.5/")]:
            self.lua(*features)
            with self.subTest(features):
                self.refused(rf"^Lua 5\.4\.\d+: lua-5\.4\.\d+/lua\.h of lua-src isn't in what the build compiles, {says}\n")
        script = "finds nothing in build/find_vendored.rs of mlua-sys 1.0.0"
        for features, says in [(["luajit"], f"for luajit {script}"), (["luajit", "luajit52"], f"for luajit {script}"),
                               (["luau"], f"for luau {script}"),
                               (["lua54", "luajit"], "finds lua54 in .* and 5 more, luajit in .* and 5 more"),
                               ([], "finds nothing in the features of mlua-sys 1.0.0 for .* and 5 more")]:
            self.lua(*features)
            with self.subTest(features):
                self.refused(rf"^lua-src: built in \S+ has to find one thing, and {says}$")
        self.lua("lua54")
        self.crates.pop(0)
        self.refused("^lua-src: built in .* finds nothing in mlua-sys$")

    def test_all_targets_have_the_lua_that_is_named(self):
        for feature, says in [("lua53", "lua53 in"), ("mlua", "nothing in")]:
            self.lua("lua54")
            others = [(target, feature if name == "lua54" and target == MACOS[0] else name)
                      for target, name in self.crates[0].features]
            self.crates[0] = replace(self.crates[0], features=frozenset(others))
            with self.subTest(feature):
                self.refused(rf"^lua-src: [^\n]* finds [^\n]*{says} the features of mlua-sys 1\.0\.0 for {MACOS[0]}[^\n]*$")

    def test_another_lua_needs_an_entry_of_its_own(self):
        self.lua("lua53")
        part = next(row for row in notices.load(self.root)["part"])
        self.assertRaises(notices.Refused, self.make)
        self.write(notices.LIST, (self.root / notices.LIST).read_text(encoding="utf-8")
                   .replace(json.dumps(part["version"]), '"5.3.6"').replace(part["read"][0]["file"], "lua-5.3.6/lua.h")
                   .replace(part["copyright"][0], "Copyright (C) 1994 Lua53.org"))
        text = self.make()
        self.assertRegex(text, r"(?m)^Lua 5\.3\.6 \(MIT\): Windows, Linux, macOS$")
        self.assertIn("Copyright (C) 1994 Lua53.org", text)
        self.assertNotIn(part["copyright"][0], text)

    def slint(self, window=("", ""), demo=("", ""), part="The pictures of Slint's Fluent widgets"):
        """Slint's compiler, and the repository's own scripts that call it, each with one thing in it replaced."""
        self.write(notices.LIST, "")
        self.write("Cargo.toml", (notices.ROOT / "Cargo.toml").read_bytes())
        self.crates.clear()
        self.own("carries", "crate", "i-slint-compiler", part=part)
        read = self.own("part", "name", "The pictures of Slint's Fluent widgets")["read"][0]
        for name, (before, after) in [("shellglow-ui", window), ("shellglow-editor-demo", demo)]:
            script = (notices.ROOT / f"crates/{name}/build.rs").read_text(encoding="utf-8")
            self.assertIn(before, script)
            self.write(f"crates/{name}/build.rs", script.replace(before, after) if before else script)
            self.write(f"crates/{name}/Cargo.toml", (notices.ROOT / f"crates/{name}/Cargo.toml").read_bytes())
        files = {f"widgets/{folder}/_dismiss.svg": "<svg/>"
                 for folder in ("common", "cupertino", "fluent", "interfaces", "material")}
        self.crate("i-slint-compiler", {"LICENSE": MIT, **files}, version=read["crate"].split("@")[1],
                   linked=(), building=WINDOWS + LINUX + MACOS)

    def test_the_pictures_that_are_named_are_those_of_the_style_a_script_chooses(self):
        self.slint()
        self.assertRegex(self.make(), r"(?m)^The pictures of Slint's Fluent widgets \(MIT\): Windows, Linux, macOS$")
        style = '.with_style("fluent".into())'
        for change, says in [((style, '.with_style("material".into())'), "material"), ((style, ""), "nothing"),
                             ((style, ".with_style(style)"), "nothing"), ((style, f"/* {style} */"), "nothing"),
                             ((style, f'{style}.with_style("material".into())'), "material"),
                             ((style, f'// {style}\n            .with_style("material".into())'), "material"),
                             (("config)", "slint_build::CompilerConfiguration::default())"), "nothing")]:
            self.slint(window=change)
            with self.subTest(change[1]):
                self.refused(rf"^i-slint-compiler: [^\n]* finds [^\n]*{says} in crates/shellglow-ui/build\.rs[^\n]*$")

    def test_a_second_style_is_noticed_however_it_is_written(self):
        """slint-build takes the last one. What can't be read as one style, named once, has to be looked at."""
        first = '.with_style("fluent".into())'
        for second, says in [('.with_style ("material".into())', "nothing"), ('.with_style/* */("material".into())', "nothing"),
                             ('.with_style // Fluent\n                ("material".into())', "nothing"),
                             ('\n            .with_style\n            ("material".into())', "nothing"),
                             ('. with_style("material".into())', "nothing"), ('.r#with_style("material".into())', "nothing"),
                             ('.with_style("material".to_string())', "nothing"), (".with_style(String::new())", "nothing"),
                             ('.with_style("\\u{66}luent".into())', "nothing"),
                             # The same one again, and one beside a comment about it.
                             (first, "nothing"), ("\n            // with_style can come twice.", "nothing"),
                             # In a statement of its own.
                             (';\n        let config = config.with_style("material".into())', "material"),
                             (';\n        let config = config.with_style ("material".into())', "nothing"),
                             (';\n        let config = slint_build::CompilerConfiguration::with_style(config, "material".into())',
                              "nothing"),
                             (';\n        let style = slint_build::CompilerConfiguration::with_style', "nothing")]:
            self.slint(window=(first, first + second))
            with self.subTest(second):
                self.refused(rf"^i-slint-compiler: [^\n]* finds [^\n]*{says} in crates/shellglow-ui/build\.rs[^\n]*$")

    def test_a_new_window_names_its_style_too(self):
        for path, source in [("build.rs", 'fn main() {\n    slint_build::compile("ui/new.slint").unwrap();\n}\n'),
                             ("build.rs", 'use slint_build::compile;\n\nfn main() {\n    compile("ui/new.slint").unwrap();\n}\n'),
                             ("build.rs", "use slint_build as maker;\n"), ("build.rs", "extern crate slint_build as maker;\n"),
                             ("build.rs", "let config = i_slint_compiler::CompilerConfiguration::new(OutputFormat::Rust);\n"),
                             ("build.rs", "use i_slint_compiler as maker;\n"),
                             ("src/lib.rs", "slint! {\n    export component New {}\n}\n"),
                             ("src/lib.rs", "slint /* */ ! {\n    export component New {}\n}\n"),
                             ("src/lib.rs", "use slint::slint as window;\n\nwindow! {\n    export component New {}\n}\n"),
                             ("src/lib.rs", "use slint::{slint /* */ as window};\n\nwindow! {\n    export component New {}\n}\n"),
                             # The compiler under another name, which no pattern for the scripts could know.
                             ("Cargo.toml", '[build-dependencies]\nmaker = { version = "1", package = "slint-build" }\n'),
                             ("Cargo.toml", "[build-dependencies.maker]\npackage='slint-build'\n"),
                             ("Cargo.toml", '[dependencies]\nmaker.package = "i-slint-compiler"\n')]:
            self.slint()
            self.write(f"crates/new/{path}", source)
            with self.subTest(source):
                self.refused(rf"^i-slint-compiler: [^\n]* finds [^\n]*nothing in crates/new/{re.escape(path)}[^\n]*$")
            (self.root / "crates/new" / path).unlink()
        self.slint()
        manifest = (self.root / "Cargo.toml").read_text(encoding="utf-8")
        self.write("Cargo.toml", manifest.replace("\nslint-build = ", '\nmaker = { package = "slint-build", version = ') + "}\n")
        self.refused(r"^i-slint-compiler: [^\n]* finds nothing in Cargo\.toml$")

    def test_another_style_needs_an_entry_for_its_pictures(self):
        material = '"fluent"', '"material"'
        self.slint(window=material, demo=material)
        self.refused(r"^The pictures of Slint's Fluent widgets: widgets/fluent/_dismiss\.svg of i-slint-compiler@\S+ isn't in "
                     r"what the build compiles, widgets/common/, widgets/interfaces/, widgets/material/$")
        self.slint(window=material, demo=material, part="Material's pictures")
        fluent = (self.root / notices.LIST).read_text(encoding="utf-8")
        self.write(notices.LIST, fluent[:fluent.index("[[part]]")])
        self.refused("(?m)^i-slint-compiler: carries Material's pictures, and no part of .* with that name is read there$")
        (self.root / notices.KEPT / "fluentui-system-icons/LICENSE").unlink()
        self.write(f"{notices.KEPT}/material/LICENSE", APACHE)
        self.row("part", {"name": "Material's pictures", "licence": "Apache-2.0", "copyright": [],
                          "source": "https://example.org/material", "texts": ["material/LICENSE"],
                          "read": [{"crate": "i-slint-compiler", "file": "widgets/material/_dismiss.svg", "pattern": "<svg"}]})
        text = self.make()
        self.assertRegex(text, r"(?m)^Material's pictures \(Apache-2\.0\): Windows, Linux, macOS$")
        self.assertNotIn("Fluent", text)

    def test_a_compiler_that_is_in_the_programs_itself_brings_every_style(self):
        self.slint()
        crate = self.crates.pop()
        self.crates.append(replace(crate, linked=frozenset(LINUX), building=crate.building - {*LINUX}))
        self.refused(r"^i-slint-compiler: is in the programs as a whole, [^\n]*: \S+ can't have folders for it$")

    def test_a_font_that_is_only_for_other_systems_stays_there(self):
        only = '    #[cfg(any(target_family = "wasm", target_os = "nto"))]\n'
        include = '    {\n        let data = include_bytes!("sharedfontique/Inter-VariableFont.ttf");\n    }\n'
        self.own("carries", "crate", "i-slint-common")
        files = {"LICENSE": MIT, "sharedfontique/Inter-VariableFont.ttf": "Inter"}
        self.crate("i-slint-common", {**files, "sharedfontique.rs": only + include})
        self.make()
        self.crates.clear()
        self.crate("i-slint-common", {**files, "sharedfontique.rs": include}, version="1.1.0")
        self.refused(r"^i-slint-common: [^\n]* finds nothing in sharedfontique\.rs of i-slint-common 1\.1\.0$")


class Features(MadeUp):
    """A feature can add code from elsewhere while Cargo.lock stays as it is. The entries about that are the repository's own,
    the crates are made up, with the sentences these entries quote, and cargo itself says what is on."""

    ASKER = "asker@1.0.0"

    def setUp(self):
        super().setUp()
        self.write("Cargo.toml", '[workspace]\nmembers = ["crates/*"]\nresolver = "2"\n\n'
                                 '[workspace.package]\nversion = "0.4.0"\n')
        self.write("rust-toolchain.toml", (notices.ROOT / "rust-toolchain.toml").read_bytes())
        self.write(".cargo/config.toml", '[source.crates-io]\nreplace-with = "made-up"\n\n'
                                         '[source.made-up]\ndirectory = "../registry/src/made-up"\n')
        colours = patch.dict(os.environ, CARGO_TERM_COLOR="always")  # where somebody has them on, too
        colours.start()
        self.addCleanup(colours.stop)
        self.lock = b""
        self.rows = [row for row in notices.load(notices.ROOT)["origin"] if "feature" in row]
        self.assertNotEqual(self.rows, [])
        self.on = {}  # by crate, all the features that there is an entry for
        for row in self.rows:
            self.on.setdefault(row["crate"], []).append(row["feature"])
        self.off = {key: [] for key in self.on}
        for key, features in self.on.items():
            files = {}
            for row in self.rows:
                if row["crate"] == key:
                    files[row["file"]] = files.get(row["file"], "") + f"// {row['says']}\n\n"
            self.publish(key, files, "[features]\n" + "".join(f"{feature} = []\n" for feature in features))
        # A crate that asks others for theirs.
        every = [f"{self.alias(key)}/{feature}" for key, features in self.on.items() for feature in features]
        self.publish(self.ASKER, {}, f"[features]\nevery = {json.dumps(every)}\n\n[dependencies]\n{self.asked(self.off)}")
        self.off[self.ASKER] = []
        self.listed()

    def alias(self, key):
        """A crate can be there in two versions: each needs a name of its own in a manifest."""
        return re.sub("[@.]", "-", key)

    def asked(self, crates):
        """The lines of a manifest that ask for these crates, each with these features."""
        return "".join('{} = {{ package = "{}", version = "={}", default-features = false, features = {} }}\n'.format(
            self.alias(key), *key.split("@"), json.dumps(features)) for key, features in crates.items())

    def publish(self, key, files, manifest):
        """Puts a crate where cargo looks for it: its archive, and the folder it was unpacked into."""
        name, version = key.split("@")
        package = f'[package]\nname = "{name}"\nversion = "{version}"\nedition = "2021"\nlicense = "MIT"\n'
        files = {"Cargo.toml": f"{package}\n{manifest}", "LICENSE": MIT, "src/lib.rs": "", **files}
        checksum = self.crate(name, files, version).checksum
        for path, text in {**files, ".cargo-checksum.json": json.dumps({"files": {}, "package": checksum})}.items():
            self.write(f"../registry/src/made-up/{name}-{version}/{path}", text)

    def graph(self, core, window=None):
        """The crates, when Shellglow's own two ask for these, by table. Cargo.lock has to be the same each time."""
        for name, tables in [("shellglow-core", core), ("shellglow-ui", window or {"dependencies": self.off})]:
            asks = "".join(f"\n[{table}]\n{self.asked(crates)}" for table, crates in tables.items())
            self.write(f"crates/{name}/src/lib.rs", "")
            self.write(f"crates/{name}/Cargo.toml", f'[package]\nname = "{name}"\nversion = "0.4.0"\nedition = "2021"\n{asks}')
        if not self.lock:
            notices.cargo(self.root, "generate-lockfile")
            self.lock = (self.root / "Cargo.lock").read_bytes()
        crates = notices.graph(self.root)
        self.assertEqual((self.root / "Cargo.lock").read_bytes(), self.lock)
        return crates

    def listed(self, *parts, **changes):
        """Writes the list: the repository's own entries for features, with these changes, and these parts."""
        self.write(notices.LIST, "")
        for row in self.rows:
            self.row("origin", row | changes)
        for part in parts:
            self.row("part", part)

    def refusals(self, crates):
        try:
            notices.make(self.root, crates)
        except notices.Refused as e:
            return sorted(str(e).splitlines())
        return []

    def questions(self, systems, of=None):
        """What the script has to ask: about each entry whose feature is on, and about no other."""
        return sorted(f"{row['crate'].replace('@', ' ')}: its feature {row['feature']} is on for {systems}, and adds what "
                      f"{row['file']} has there: {notices.unmarked(row['says'])!r}. {notices.LIST} has to say which entry has "
                      "the notices of that" for row in self.rows if row["crate"] in (self.on if of is None else of))

    def test_a_feature_is_asked_about_where_it_is_on_in_the_programs(self):
        on, off = {"dependencies": self.off | self.on}, {"dependencies": self.off}
        every = "Windows, Linux, macOS"
        for why, core, window, systems in [
                ("nothing asks for them", off, off, None),
                ("a crate of Shellglow's asks", on, off, every),
                ("the other one asks", off, on, every),
                ("one asks, and for one target", off | {"target.aarch64-unknown-linux-gnu.dependencies": self.on}, off,
                 "Linux on ARM64"),
                ("another crate asks", {"dependencies": self.off | {self.ASKER: ["every"]}}, off, every),
                # None of these goes into a program.
                ("a test asks", off | {"dev-dependencies": self.on}, off, None),
                ("a build script asks", off | {"build-dependencies": self.on}, off, None),
                ("they are only for a build script", {"build-dependencies": self.off | self.on},
                 {"build-dependencies": self.off}, None)]:
            with self.subTest(why):
                self.assertEqual(self.refusals(self.graph(core, window)), self.questions(systems) if systems else [])

    def test_two_versions_of_a_crate_are_told_apart(self):
        versions = {}
        for key in self.on:
            versions.setdefault(key.split("@")[0], []).append(key)
        pairs = [there for there in versions.values() if len(there) == 2]
        first, second = ({key: self.on[key] for key in there} for there in zip(*pairs))
        for there in (first, second):
            with self.subTest([*there]):
                self.assertEqual(self.refusals(self.graph({"dependencies": self.off | there})),
                                 self.questions("Windows, Linux, macOS", there))
        # And when one of them only helps to build.
        tools = {key: [] for key in (*second, self.ASKER)}
        linked = {key: [] for key in self.off if key not in tools}
        crates = self.graph({"dependencies": linked | first, "build-dependencies": tools | second},
                            {"dependencies": linked, "build-dependencies": tools})
        self.assertEqual(self.refusals(crates), self.questions("Windows, Linux, macOS", first))

    def test_what_a_feature_adds_needs_an_entry_that_covers_it(self):
        on, off = (self.graph({"dependencies": self.off | features}) for features in (self.on, {}))
        self.assertNotIn("with its feature", notices.make(self.root, off))
        self.listed(here="Their origin")
        said = self.refusals(on)
        self.assertEqual(len(said), len(self.rows))
        for line in said:
            self.assertRegex(line, r"^\S+: \S+ has something from Their origin, which has no entry: ")
        part = {"name": "Their origin", "licence": "MIT", "source": "https://example.org/origin", "texts": ["origin/LICENSE"],
                "copyright": ["Copyright (c) 2020 Ben Example"],
                "read": [{"crate": row["crate"], "file": row["file"], "pattern": re.escape(row["says"].split()[0])}
                         for row in self.rows]}
        self.write(f"{notices.KEPT}/origin/LICENSE", MIT.replace("Ada", "Ben"))
        self.listed(part, here="Their origin")
        text = notices.make(self.root, on)
        self.assertIn("Copyright (c) 2020 Ben Example", text)
        there = notices.flat(text.split("\nWHAT CRATES HAVE FROM EACH OTHER\n")[1].split("\nLEFT OUT\n")[0])
        for row in self.rows:
            self.assertIn(f"{row['crate'].replace('@', ' ')}, with its feature {row['feature']} for Windows, Linux, macOS, "
                          f"{row['file']}: \"{notices.unmarked(row['says'])}\" (Their origin)", there)
        # One for other systems won't do, nor one for what isn't in the programs.
        for crates, changes, says in [(on, {"systems": ["Linux"]}, "isn't there for Windows, macOS"), (off, {}, "isn't on")]:
            self.listed(part | changes, here="Their origin")
            said = self.refusals(crates)
            with self.subTest(says):
                self.assertEqual(len(said), len(self.rows))
                for line in said:
                    self.assertIn(says, line)


class Entries(MadeUp):
    """What packaging/notices holds is as good as its upkeep: each line has to be used, and to be true."""

    def kept(self, version="1.0.0", commit=COMMIT):
        self.write("packaging/notices/texts/bare/LICENSE", MIT)
        self.entry(f"""[[crate]]
            crates = ["bare@{version}"]
            source = "https://example.org/bare"
            commit = "{commit}"
            texts = ["bare/LICENSE"]""")

    def part(self, **changes):
        part = {"name": "Lua", "version": "5.4.9", "licence": "MIT", "source": "https://example.org/lua",
                "copyright": ["Copyright (C) 1994-2026 Lua.org, PUC-Rio."],
                "read": [{"crate": "lua-sys@1.0.0", "file": "lua/lua.h", "pattern": 'LUA_VERSION "([0-9.]+)"'}]}
        part.update(changes)
        self.row("part", part)

    def lua(self, number="5.4.9", linked=LINUX):
        self.entry('[[carries]]\ncrate = "lua-sys"\nwhere = ["lua/"]\nwhat = "Lua."')
        header = f'#define LUA_VERSION "{number}"\n/* Copyright (C) 1994-2026 Lua.org, PUC-Rio.\n * {MIT_TERMS} */\n'
        self.crate("lua-sys", {"LICENSE": MIT, "lua/lua.h": header, "lua/lua.c": "int lua;\n"}, linked=linked)

    def test_an_entry_for_a_version_nobody_uses_stops_it(self):
        self.crate("bare", {}, version="1.0.1")
        self.kept()
        self.refused(r"bare@1\.0\.0: .*isn't used")

    def test_an_entry_for_a_crate_that_brings_its_text_stops_it(self):
        self.crate("bare", {"LICENSE": MIT})
        self.kept()
        self.refused(r"bare@1\.0\.0: .*itself")

    def test_an_entry_has_the_text_or_says_that_it_is_missing(self):
        self.crate("bare", {}, licence="Unicode-3.0")
        self.kept()
        self.refused(r"bare@1\.0\.0: .*Unicode-3\.0.*why")
        self.entry('missing = "It is nowhere."')
        self.assertIn("It is nowhere.", self.notes(self.make()))
        self.crates.clear()
        self.crate("bare", {})
        self.refused(r"bare@1\.0\.0: .*missing, and has it")

    def test_an_entry_names_the_commit_the_crate_was_published_from(self):
        self.crate("bare", {})
        self.kept(commit=COMMIT[::-1])
        self.refused(rf"bare@1\.0\.0: .*{COMMIT}")

    def test_a_text_from_elsewhere_says_where_from(self):
        self.crate("bare", {}, licence="MPL-2.0")
        self.write("packaging/notices/texts/mozilla/MPL-2.0.txt", MPL)
        self.entry(f"""[[crate]]
            crates = ["bare@1.0.0"]
            source = "https://example.org/bare"
            commit = "{COMMIT}"
            from = "https://example.org/MPL"
            texts = ["mozilla/MPL-2.0.txt"]""")
        self.assertRegex(self.make(), r"(?m)^    [0-9a-f]{8}  MPL-2\.0\.txt from https://example\.org/MPL$")

    def test_two_entries_for_one_crate_stop_it(self):
        self.crate("bare", {})
        self.kept()
        self.kept()
        self.refused(r"bare@1\.0\.0 twice")

    def test_a_text_nobody_names_stops_it(self):
        self.crate("fine", {"LICENSE": MIT})
        self.write("packaging/notices/texts/old/LICENSE", MIT)
        self.refused(r"texts/old/LICENSE: .*no entry")

    def test_a_text_that_cannot_be_read_stops_it(self):
        self.kept()
        self.crate("bare", {})
        self.write(f"{notices.KEPT}/bare/LICENSE", MIT.replace("Ada", "Félix").encode("latin-1"))
        self.refused(r"(?m)^packaging/notices/texts/bare/LICENSE isn't UTF-8: (?!.*left-out)")  # it has to be mended

    def test_a_text_that_is_not_there_stops_it(self):
        self.crate("bare", {})
        self.kept()
        (self.root / "packaging/notices/texts/bare/LICENSE").unlink()
        self.refused(r"bare/LICENSE")

    def test_a_part_is_in_the_systems_of_its_crate(self):
        self.lua()
        self.part()
        text = self.make()
        self.assertRegex(text, r"(?m)^Lua 5\.4\.9 .*: Linux$")
        self.assertIn("https://example.org/lua", text)

    def test_a_part_can_be_in_some_of_the_systems_of_its_crate(self):
        self.lua(linked=WINDOWS + LINUX)
        self.part(systems=["Windows"])
        self.assertRegex(self.make(), r"(?m)^Lua 5\.4\.9 .*: Windows$")
        self.part(name="Another", systems=["Windows", "macOS"])
        self.refused(r"Another 5\.4\.9: .*macOS")

    def test_a_file_under_other_terms_than_its_crate_needs_their_text(self):
        blur = "<!-- SPDX-FileCopyrightText: 2015 Kim Example\nSPDX-License-Identifier: LGPL-2.1-or-later -->\n<protocol/>\n"
        own = "// SPDX-License-Identifier: MIT\n"
        self.crate("protocols", {"LICENSE": MIT, "src/lib.rs": own, "blur.xml": blur, "tests/a.rs": own.replace("MIT", "ISC")})
        self.refused(r"protocols 1\.0\.0: blur\.xml .*LGPL-2\.1-or-later")
        self.crate("others", {"LICENSE": MIT, "COPYING": POINTER, "src/a.rs": own.replace("MIT", "NCSA")})
        self.refused(r"others 1\.0\.0: src/a\.rs is under NCSA \(KNOWN [^\n]*\), and no text here says that")
        self.crates.pop()
        self.write("packaging/notices/texts/kde/LGPL.txt", LGPL)
        part = {"name": "The blur", "version": "1", "licence": "LGPL-2.1-or-later", "texts": ["kde/LGPL.txt"],
                "copyright": ["SPDX-FileCopyrightText: 2015 Kim Example"]}
        read = {"crate": "protocols", "file": "blur.xml", "pattern": "Kim Example", "is": "1"}
        # The text of a work that only has something in common with the crate isn't the crate's.
        self.part(**part, read=[read | {"alike": True}])
        self.refused(r"^protocols 1\.0\.0: blur\.xml .*LGPL-2\.1-or-later")
        self.write(notices.LIST, "")
        self.part(**part, read=[read])
        self.make()

    def test_all_that_a_file_says_of_its_licence_is_read(self):
        another = "names a licence that isn't the crate's: 'SPDX-License-Identifier:"
        for said, says in [("curl", r"is under curl \(KNOWN [^\n]* of curl\), and no text here says that"),
                           ("MIT AND curl", r"is under MIT AND curl \(KNOWN [^\n]* of curl\), and no text here says that"),
                           ("MIT, with parts under curl", f"{another} MIT, with parts under curl'"),
                           ("MIT Apache-2.0", f"{another} MIT Apache-2.0'"), ("", f"{another}'")]:
            for comment in ("// {}\n", "/* {} */\n", "<!-- {} -->\n", "<!-- {} --!>\n", "//! It starts with `{}`.\n"):
                self.crates.clear()
                self.crate("says", {"LICENSE": MIT, "src/a.rs": comment.format(f"SPDX-License-Identifier: {said}")})
                with self.subTest(said, comment=comment):
                    self.refused(rf"^says 1\.0\.0: src/a\.rs {says}: ")
        for said in ("MIT", "mit", "MIT OR Apache-2.0", "(MIT)", "curl OR MIT"):
            self.crates.clear()
            self.crate("says", {"LICENSE": MIT, "src/a.rs": f"// SPDX-License-Identifier: {said}\n"})
            with self.subTest(said):
                self.make()

    def test_the_version_of_a_part_is_the_one_in_use(self):
        self.lua(number="5.4.10")
        self.part()
        self.refused(r"Lua 5\.4\.9: .*5\.4\.10.*5\.4\.9")

    def test_a_version_that_is_read_nowhere_stops_it(self):
        self.lua()
        self.part(read=[{"crate": "lua-sys", "file": "lua/lua.h", "pattern": "LUA_VERSION"}])
        self.refused(r"Lua 5\.4\.9: .*version")

    def test_a_part_of_a_crate_nobody_uses_stops_it(self):
        self.crate("fine", {"LICENSE": MIT})
        self.part()
        self.refused(r"Lua 5\.4\.9: lua-sys@1\.0\.0 isn't used")

    def test_a_part_a_crate_is_said_to_carry_has_its_entry(self):
        self.crate("zip-sys", {"LICENSE": MIT, "zip/zip.c": 'char *version = "1.3";\n'})
        self.crate("zip", {"LICENSE": MIT, "src/lib.rs": '//! Reads what Zip "1.3" writes.\n'})
        self.entry('[[carries]]\ncrate = "zip-sys"\nwhere = ["zip/"]\nwhat = "Zip."\npart = "Zip"')
        there = {"crate": "zip-sys@1.0.0", "file": "zip/zip.c", "pattern": 'version = "([0-9.]+)"'}
        self.part(name="Crc", version="1.3", licence="public domain", copyright=[], read=[there])
        self.refused(r"zip-sys: carries Zip, and no part")
        elsewhere = {"crate": "zip", "file": "src/lib.rs", "pattern": 'Zip "([0-9.]+)"'}
        self.part(name="Zip", version="1.3", licence="public domain", copyright=[], read=[elsewhere])
        self.refused(r"zip-sys: carries Zip, and no part")
        self.part(name="Zip", version="1.3", licence="public domain", copyright=[], read=[there])
        self.make()

    def test_a_part_needs_the_text_of_its_licence(self):
        self.lua()
        self.write("packaging/notices/texts/unicode/LICENSE", UNICODE)
        for licence, partly, missing in [("ISC", [], "ISC"), ("MIT AND Unicode-3.0", [], "MIT AND Unicode-3.0"),
                                         ("MIT", ["Unicode-3.0"], "Unicode-3.0"),
                                         ("MIT OR ISC", ["Unicode-3.0"], "Unicode-3.0"),
                                         ("MIT", ["MIT", "LGPL-2.1-only"], "LGPL-2.1-only"), ("NCSA", [], "NCSA (KNOWN"),
                                         ("MIT", ["NCSA"], "NCSA (KNOWN"), ("MIT", ["curl"], "curl (KNOWN"),
                                         ("MIT", ["example-1.0"], "example-1.0 (KNOWN"), ("MIT-only", [], "MIT-only (KNOWN"),
                                         ("MIT", ["Bitstream-Vera"], "Bitstream-Vera"), ("public domain", ["ISC"], "ISC")]:
            self.write("packaging/notices/parts.toml", "")
            self.entry('[[carries]]\ncrate = "lua-sys"\nwhere = ["lua/"]\nwhat = "Lua."')
            self.entry('[[note]]\ntitle = "Tables"\nfacts = "Some."\ntexts = ["unicode/LICENSE"]')
            self.part(licence=licence, **({"partly": partly} if partly else {}))
            with self.subTest(licence, partly=partly):
                self.refused(rf"^Lua 5\.4\.9: has no text of its licence, {re.escape(missing)}[^\n]*$")
        self.part(name="Tables", partly=["Unicode-3.0"], texts=["unicode/LICENSE"])
        self.part(name="Nothing", licence="public domain", copyright=[])
        self.refused(r"^Lua 5\.4\.9: has no text of its licence, [^\n]*$")

    def test_what_some_of_a_part_is_under_isnt_said_in_a_sentence(self):
        """There, a name in small letters would be a word like any other."""
        self.lua()
        for licence in ("MIT, with files under curl", "MIT, with parts under example-1.0", "MIT, with files under NCSA",
                        "public domain, with files under curl", "under the MIT licence"):
            for change in ({"licence": licence}, {"partly": [licence]}):
                self.write(notices.LIST, "")
                self.entry('[[carries]]\ncrate = "lua-sys"\nwhere = ["lua/"]\nwhat = "Lua."')
                self.part(**change)
                with self.subTest(change):
                    self.refused(rf"^Lua 5\.4\.9: '{re.escape(licence)}' isn't a licence expression$")
        self.write(notices.LIST, "")
        self.entry('[[carries]]\ncrate = "lua-sys"\nwhere = ["lua/"]\nwhat = "Lua."')
        self.write(f"{notices.KEPT}/lua/OTHERS", APACHE + UNICODE)
        self.part(partly=["Apache-2.0", "Unicode-3.0"], texts=["lua/OTHERS"])
        self.assertIn("\nLua 5.4.9 (MIT, with parts under Apache-2.0 and Unicode-3.0): Linux\n", self.make())

    def test_a_work_with_passages_in_common_is_apart_from_what_crates_have_in_them(self):
        """What two have in common doesn't say which has it from the other, or whether one has."""
        cube = "// Halve it three times.\nfn cube() {}\n"
        self.crate("curve", {"LICENSE": MIT, "src/cube.rs": cube})
        self.crate("round", {"LICENSE": MIT, "src/circle.rs": "// From Shapes 2.\nfn circle() {}\n", "src/cube.rs": cube})
        self.write(f"{notices.KEPT}/shapes/LICENSE", MIT.replace("Ada", "Ben"))
        same = {"crate": "curve", "file": "src/cube.rs", "pattern": "Halve it three times", "is": "2", "alike": True}
        says = {"crate": "round", "file": "src/circle.rs", "pattern": r"From Shapes (\d)"}
        entry = "Shapes 2 (MIT): Windows, Linux, macOS\n    Copyright (c) 2020 Ben Example\n"
        for read, inside, common in [
                ([same], "", f"{entry}    has passages in common with curve 1.0.0\n    from "),
                ([says], f"{entry}    in round 1.0.0\n    from ", ""),
                ([same, says], f"{entry}    in round 1.0.0\n    has passages in common with curve 1.0.0\n    from ", ""),
                ([says, same | {"crate": "round"}], f"{entry}    in round 1.0.0\n    from ", "")]:
            self.write(notices.LIST, "")
            self.part(name="Shapes", version="2", texts=["shapes/LICENSE"], read=read,
                      copyright=["Copyright (c) 2020 Ben Example"])
            text = self.make()
            parts, rest = text.split("\nCRATES\n")
            works = rest.split("\nWORKS WITH PASSAGES IN COMMON\n")[1].split("\nLEFT OUT\n")[0]
            with self.subTest(read):
                for there, wanted in [(parts, inside), (works, common)]:
                    self.assertIn(wanted, there)
                    self.assertEqual("Shapes" in there, bool(wanted))
                self.assertEqual("isn't confirmed" in works, bool(common))
                self.assertEqual(text.count("Copyright (c) 2020 Ben Example"), 2, "in the entry, and in its text")

    def test_the_copyright_lines_of_a_part_stand_in_its_text(self):
        self.lua()
        self.part(copyright=["Copyright (C) 1994-2024 Lua.org, PUC-Rio."])
        self.refused(r"Lua 5\.4\.9: .*1994-2024")

    def test_a_copyright_line_can_stand_in_the_font_alone(self):
        says = "© 2021 Ida Example. All Rights Reserved."
        self.crate("fine", {"LICENSE": MIT})
        self.write("assets/fonts/OFL-Round.txt", TEXTS["OFL-1.1"])
        font = {"licence": "OFL-1.1", "version": "2.1", "texts": ["/assets/fonts/OFL-Round.txt"],
                "read": [{"file": "assets/fonts/Round.ttf", "pattern": r"Version (\d\.\d)"}]}
        line = TEXTS["OFL-1.1"].splitlines()[0]
        self.part(name="Round", copyright=[line, says], **font)
        self.write("assets/fonts/Round.ttf", b"\0\1\0\0" + f"{says}Version 2.1".encode("utf-16-be"))
        self.assertIn(f"\nRound 2.1 (OFL-1.1): Windows, Linux, macOS\n    {line}\n    {says}\n    from ", self.make())
        self.write("assets/fonts/Round.ttf", b"\0\1\0\0" + "© 2022 Ida Example. Version 2.1".encode("utf-16-be"))
        self.refused(r"^Round 2\.1: none of its texts says '© 2021 Ida Example\. All Rights Reserved\.'$")

    def test_a_part_read_from_the_repository_names_its_systems_and_packages(self):
        self.crate("fine", {"LICENSE": MIT})
        self.write("packaging/linux/appimage.sh", 'fetch "https://example.org/runtime/20251108/runtime"\n')
        self.write("packaging/notices/texts/runtime/LICENSE", MIT)
        self.part(name="The runtime", version="20251108", texts=["runtime/LICENSE"], systems=["Linux"],
                  packages="the AppImage", copyright=["Copyright (c) 2020 Ada Example"], commit=COMMIT,
                  read=[{"file": "packaging/linux/appimage.sh", "pattern": r"runtime/(\d+)/"}])
        self.assertRegex(self.make(), r"(?m)^The runtime 20251108 .*: Linux, only in the AppImage$")
        self.write("packaging/linux/appimage.sh", 'fetch "https://example.org/runtime/20260101/runtime"\n')
        self.refused(r"The runtime 20251108: .*20260101.*20251108")

    def test_a_part_can_hang_on_the_version_of_another(self):
        self.crate("fine", {"LICENSE": MIT})
        self.write("rust-toolchain.toml", '[toolchain]\nchannel = "1.99.1"\n')
        self.write("packaging/notices/texts/std/LICENSE", MIT)
        self.part(name="gimli", inside="the Rust standard library", version="0.34.0", texts=["std/LICENSE"],
                  systems=["Linux"], copyright=["Copyright (c) 2020 Ada Example"],
                  read=[{"file": "rust-toolchain.toml", "pattern": 'channel = "(.+)"', "is": "1.99.1"}])
        self.assertRegex(self.make(), r"(?m)^gimli 0\.34\.0, in the Rust standard library \(MIT\): Linux$")
        self.write("rust-toolchain.toml", '[toolchain]\nchannel = "1.100.0"\n')
        self.refused(r"gimli 0\.34\.0, in the Rust standard library: .*1\.100\.0.*1\.99\.1")

    def test_a_font_without_an_entry_stops_it(self):
        self.crate("fine", {"LICENSE": MIT})
        self.write("assets/fonts/New.ttf", "Version 1.5".encode("utf-16-be"))
        self.refused(r"assets/fonts/New\.ttf")
        self.write("assets/fonts/New.txt", MIT)
        self.part(name="New", version="1.5", texts=["/assets/fonts/New.txt"], copyright=["Copyright (c) 2020 Ada Example"],
                  read=[{"file": "assets/fonts/New.ttf", "pattern": r"Version (\d\.\d)"}])
        self.assertRegex(self.make(), r"(?m)^New 1\.5 .*: Windows, Linux, macOS$")

    def test_a_text_left_out_has_to_be_there_to_leave_out(self):
        self.crate("ui", {"LICENSE": MIT, "LICENSES/LicenseRef-Paid.md": "The Paid License.\n"})
        self.entry('[[left-out]]\ncrates = ["ui"]\nfiles = ["LICENSES/LicenseRef-Paid.md"]\nwhy = "Not the option used."')
        text = self.make()
        self.assertNotIn("The Paid License.", text)
        self.assertIn("Not the option used.", text)
        self.entry('[[left-out]]\ncrates = ["ui"]\nfiles = ["LICENSES/LicenseRef-Old.md"]\nwhy = "Not the option used."')
        self.refused(r"ui: .*LicenseRef-Old\.md")
        # One version of a crate can be named alone.
        self.crates.clear()
        self.write(notices.LIST, "")
        for version in "1.0.0", "2.0.0":
            self.crate("ui", {"LICENSE": MIT, "NOTICE": b"\xff"}, version=version)
        self.row("left-out", {"crates": ["ui@1.0.0"], "files": ["NOTICE"], "why": "Nobody can read it."})
        self.refused(r"^ui 2\.0\.0: NOTICE isn't UTF-8: [^\n]*$")

    def test_words_said_to_be_in_a_crate_are_there(self):
        self.crate("curve", {"LICENSE": MIT, "src/quad.rs": "// Ported from an example.\nfn quad() {}\n"})
        self.entry('[[origin]]\ncrate = "curve"\nfile = "src/quad.rs"\nsays = "Ported from an example."')
        text = self.make()
        self.assertIn("Ported from an example.", self.notes(text))
        self.entry('[[origin]]\ncrate = "curve"\nfile = "src/quad.rs"\nsays = "Ported from a book."')
        self.refused(r"curve: .*Ported from a book")
        # What only helps to build isn't in the programs, and no entry is about it.
        self.write(notices.LIST, "")
        self.crate("maker", {"LICENSE": MIT, "src/quad.rs": "// Ported from a film.\nfn quad() {}\n"}, linked=(), building=LINUX)
        self.entry('[[origin]]\ncrate = "maker"\nfile = "src/quad.rs"\nsays = "Ported from a film."')
        self.refused(r"^maker: src/quad\.rs doesn't say 'Ported from a film\.' any more$")

    def test_words_that_go_over_two_lines_are_printed_without_the_marks_of_a_comment(self):
        self.crate("curve", {"LICENSE": MIT, "src/quad.rs": "    /// Ported from\n    /// an example.\nfn quad() {}\n",
                             "src/line.rs": "/* Ported from\n * a book. */\nfn line() {}\n"})
        self.entry('[[origin]]\ncrate = "curve"\nfile = "src/quad.rs"\nsays = """\nPorted from\n    /// an example."""')
        self.entry('[[origin]]\ncrate = "curve"\nfile = "src/line.rs"\nsays = """\nPorted from\n * a book."""')
        said = self.notes(self.make())
        self.assertIn('curve 1.0.0, src/quad.rs: "Ported from an example."', said)
        self.assertIn('curve 1.0.0, src/line.rs: "Ported from a book."', said)

    def test_words_stop_where_their_sentence_does(self):
        for path, said, rest in [("src/a.rs", "// It is from the odd", "\n// drafts of Ben.\n"),
                                 ("src/a.rs", "// From odd", ", by Ben.\n"),
                                 ("src/a.h", "/* From odd,\n * licensed", " but not by Ben. */\n"),
                                 ("src/a.rs", "//! From the odd crate", "\n//! (without its tests).\n"),
                                 ("src/a.rs", "// Ported from odd:", "\n// https://example.org/odd\nfn a() {}\n"),
                                 ("README.md", "It is from the odd", "\ndrafts of Ben.\n"),
                                 ("src/a.rs", "// Placed in the public domain by", " Ben Example.\n"),
                                 ("src/a.rs", "// Placed in the public domain by", "\n// Ben Example.\n"),
                                 ("src/a.h", "/* In the public domain, by", "\n   Ben Example */\n"),
                                 ("README.md", "It is by", " Ben.\n"),
                                 ("src/a.rs", "// From odd", " 0.6 and even\n"),
                                 ("src/a.rs", "// From odd 0.", "6 and even\n"),
                                 ("src/a.rs", "// From odd", ".rs, by Ben\n"),
                                 ("src/a.rs", "// From odd 0.6", " `Any::cast`\n"),
                                 ("src/a.rs", "// From odd", " - Ben Example\n"),
                                 ("src/a.rs", "// From odd", " – Ben Example\n"),
                                 ("src/a.rs", "// From odd", "`) by Ben\n"),
                                 ("src/a.rs", "// From odd", "\n// It is fast.\n"),
                                 ("src/a.rs", "// From odd", "\r\n// It is fast.\n"),
                                 # Over two paragraphs, and over two comments.
                                 ("src/a.rs", "// From the drafts\n//\n// of 2014, by", " Ben Example\n"),
                                 ("README.md", "From the drafts:\n\n* of 2014, by", " Ben Example\n"),
                                 ("src/a.rs", "//! From odd\n\n// Made by", " Ben Example\n"),
                                 # A name such as this one ends no sentence either.
                                 ("src/a.rs", "// Taken from the `matches!`", " macro of odd, by Ben\n"),
                                 ("src/a.rs", "// Taken from the `matches", "!` macro of odd, by Ben\n"),
                                 ("src/a.rs", "// Taken from [`odd?`]", " by Ben\n"),
                                 ("src/a.h", "int a; /* From odd", ", by Ben */ int b;\n"),
                                 # The mark of a comment ends no sentence.
                                 ("src/a.rs", "//! From odd, by\n//!", " Ben Example.\n"),
                                 ("src/a.rs", "//! From odd, by\n//", "! Ben Example.\n"),
                                 ("src/a.h", "/*! From odd, by\n *", " Ben Example. */\n"),
                                 ("src/a.rs", "// From the drafts\n//\n//", " of 2014, by Ben Example\n"),
                                 ("src/a.rs", "//! From the drafts\n//!\n//!", " of 2014, by Ben Example\n"),
                                 # Once it is whole, once it isn't.
                                 ("src/a.rs", "// From odd\nfn a() {}\n// From odd", " by Ben\n")]:
            says = re.sub(r"^\W*(?:From odd\nfn a\(\) {}\n// )?", "", said)
            self.crates.clear()
            self.crate("quoted", {"LICENSE": MIT, path: said + rest})
            line = len(said.rstrip("/!* ").splitlines())
            with self.subTest(said + rest):
                self.write(notices.LIST, "")
                self.row("origin", {"crate": "quoted", "file": path, "says": says})
                self.refused(rf"^quoted 1\.0\.0: {re.escape(path)} goes on after {re.escape(repr(says))} in line {line}: "
                             r".*parts\.toml has to quote the whole sentence, or to the end of its paragraph$")
                self.write(notices.LIST, "")
                whole = (says + rest).removesuffix("fn a() {}\n").removesuffix(" */\n").rstrip("\n")
                self.row("origin", {"crate": "quoted", "file": path, "says": whole})
                self.make()
        # What comes next is code, another sentence, another paragraph or another comment.
        for before, says, rest in [("// ", "From odd", "\nfn a() {}\n"), ("// ", "From odd", "\n\n// based on nothing\n"),
                                   ("// ", "From odd", "\n//\n// Based on nothing\n"), ("// ", "From odd", ". see below\n"),
                                   ("// ", "From odd.", " see below\n"), ("// ", "From odd.", "\n// It is fast.\n"),
                                   ("// (", "From odd", ".) It is fast.\n"), ("// **", "From odd.", "** It is fast.\n"),
                                   ("// `", "From odd", "`. It is fast.\n"), ("// It is ", "(from odd.)", " It is fast.\n"),
                                   ("// _", "From odd", "_\n"), ("// ", "From odd", "\n/// Adds one.\n"),
                                   ("/// ", "From odd", "\n// Adds one.\n"), ("// ", "From odd", "\n// TODO: take the new one\n"),
                                   ("fn a() {} // ", "From odd", "\nfn b() {}\n"), ("/* ", "From odd", " */ int a;\n"),
                                   ("// ", "From odd", "\n"), ("//! ", "From odd.\n//!", " It is fast.\n"),
                                   ("// ", "From odd!", " It is fast.\n"), ("// ", "From odd", "? It is fast.\n"),
                                   ("/* ", "From odd */", " int a;\n"), ("int a; /* ", "From odd */", " int b;\n"),
                                   ("int a; /* ", "From odd", " */ int b;\n"),
                                   *(("// ", f"From odd.{sign}", " It is fast.\n") for sign in "\"'`)]*_>»”’"),
                                   # What it can't see, and says so at its top.
                                   ("fn a() {} // ", "From odd, by", "\n          // Ben Example\n"),
                                   ("@ ", "From odd, by", "\n@ Ben Example\n"),
                                   ("/* ", "From odd, by", " */\n/* Ben Example */\n"),
                                   ("/* ", "From odd, by", " */\n// Ben Example\n"),
                                   ("// ", "From odd, by", "\n/* Ben Example */\n"),
                                   ("// ", "From odd, by", "\n// ----\n// Ben Example\n"),
                                   ("/* ", "From odd, by", "\n// Ben Example */\n"),
                                   ("// ", "From vec!", " of odd, by Ben Example\n")]:
            self.crates.clear()
            self.crate("quoted", {"LICENSE": MIT, "src/a.rs": before + says + rest})
            self.write(notices.LIST, "")
            self.row("origin", {"crate": "quoted", "file": "src/a.rs", "says": says})
            with self.subTest(before + says + rest):
                self.make()
        for says, rest in [("From odd", " -->\nIt is fast.\n"), ("From odd -->", "\nIt is fast.\n"),
                           ("From odd, by", " -->\n<!-- Ben Example -->\n")]:  # it can't see this one either
            self.crates.clear()
            self.crate("quoted", {"LICENSE": MIT, "README.md": f"# Odd\n\n<!-- {says}{rest}"})
            self.write(notices.LIST, "")
            self.row("origin", {"crate": "quoted", "file": "README.md", "says": says})
            with self.subTest(says + rest):
                self.make()

    def test_words_that_another_version_has_in_another_file_need_an_entry(self):
        for name in "curve", "curve@1.0.0":
            self.crates.clear()
            self.write("packaging/notices/parts.toml", "")
            self.crate("curve", {"LICENSE": MIT, "src/line.rs": "// Ported from an example.\n",
                                 "src/quad.rs": "    /// Ported from\n    /// an example.\n"})
            self.entry(f'[[origin]]\ncrate = "{name}"\nfile = "src/quad.rs"\nsays = """\nPorted from\n    /// an example."""')
            with self.subTest(name):
                self.assertEqual(self.make().count("Ported from an example."), 1, "once for a version is enough")
                self.crate("curve", {"LICENSE": MIT, "src/quad/mod.rs": "//! Ported from an\n//! example.\n"}, version="2.0.0")
                asked = r"^curve 2\.0\.0: src/quad/mod\.rs says 'Ported from an example\.', and .*parts\.toml names another file"
                self.refused(asked)
                before = (self.root / notices.LIST).read_bytes()
                self.entry('[[origin]]\ncrate = "curve"\nfile = "src/quad/mod.rs"\nsays = "Ported from an"')
                self.refused(r"^curve 2\.0\.0: src/quad/mod\.rs goes on after 'Ported from an' in line 1: [^\n]*\n" + asked[1:])
                self.write(notices.LIST, before)
                self.entry('[[origin]]\ncrate = "curve"\nfile = "src/quad/mod.rs"\nsays = """\nPorted from an\n//! example."""')
                text = self.make()
                self.assertIn('curve 1.0.0, src/quad.rs: "Ported from an example."', text)
                self.assertIn('curve 2.0.0, src/quad/mod.rs: "Ported from an example."', text)

    def test_what_a_crate_has_from_another_in_the_list_is_not_in_the_notes(self):
        self.crate("memory", {"LICENSE": MIT.replace("Ada", "Ben")})
        self.crate("sets", {"LICENSE": MIT, "src/set.rs": "// Adapted from memory.\nfn a() {}\n// Its table is Lua's.\nfn b() {}\n"})
        self.lua()
        self.part()
        self.entry('[[origin]]\ncrate = "sets"\nfile = "src/set.rs"\nsays = "Adapted from memory."\nhere = "memory"')
        self.entry('[[origin]]\ncrate = "sets"\nfile = "src/set.rs"\nsays = "Its table is Lua\'s."\nhere = "Lua"')
        text = self.make()
        self.assertIn('sets 1.0.0, src/set.rs: "Adapted from memory." (memory)', text)
        self.assertIn('sets 1.0.0, src/set.rs: "Its table is Lua\'s." (Lua)', text)
        self.assertNotIn("src/set.rs", self.notes(text))
        # Words that aren't there any more stop it all the same.
        self.crates.pop(1)
        self.crate("sets", {"LICENSE": MIT, "src/set.rs": "// Its table is Lua's.\nfn b() {}\n"}, version="1.0.1")
        self.refused(r"^sets: src/set\.rs doesn't say 'Adapted from memory\.' any more$")

    def test_what_a_crate_has_from_another_needs_the_entry_of_that_one(self):
        self.crate("sets", {"LICENSE": MIT, "src/set.rs": "// Adapted from memory.\nfn a() {}\n"})
        self.entry('[[origin]]\ncrate = "sets"\nfile = "src/set.rs"\nsays = "Adapted from memory."\nhere = "memory"')
        self.refused(r"^sets: src/set\.rs has something from memory, which has no entry")
        # A tool of the build has none either.
        self.crate("memory", {"LICENSE": MIT}, linked=(), building=LINUX)
        self.refused(r"^sets: src/set\.rs has something from memory, which has no entry")
        self.crate("memory", {"LICENSE": MIT}, version="2.0.0", linked=LINUX)
        self.make()

    def test_an_entry_for_a_feature_is_true(self):
        entry = {"crate": "names@1.0.0", "feature": "html", "file": "src/names.rs", "says": "Names of an example."}
        self.crate("names", {"LICENSE": MIT, "src/names.rs": "// Names of an example.\n"}, offers=("html",))
        self.row("origin", entry)
        self.assertNotIn("Names of an example.", self.make())
        for change, says in [({"feature": "htlm"}, r"^names 1\.0\.0: has no feature htlm, and \S+ says that it adds what "
                                                   r"src/names\.rs has there: 'Names of an example\.'$"),
                             ({"says": "Names of another."}, r"^names@1\.0\.0: src/names\.rs doesn't say 'Names of another\.'"),
                             ({"file": "src/a.rs"}, r"^names@1\.0\.0: src/a\.rs doesn't say 'Names of an example\.' any more\n"
                                                    r"names 1\.0\.0: src/names\.rs says 'Names of an example\.', and \S+ names "
                                                    r"another file or version for that$"),
                             # Each version has to be looked at, or a feature of the next one isn't asked about.
                             ({"crate": "names@1.0.1"}, r"^names@1\.0\.1: src/names\.rs doesn't say 'Names of an example\.' any "
                                                        r"more\nnames 1\.0\.0: src/names\.rs says 'Names of an example\.', and "),
                             ({"crate": "names"}, "names has a feature, html: that needs the version, name@version$")]:
            self.write(notices.LIST, "")
            self.row("origin", entry | change)
            with self.subTest(change):
                self.refused(says)

    def test_what_a_feature_adds_can_be_from_another_crate(self):
        self.row("origin", {"crate": "names@1.0.0", "feature": "html", "file": "src/names.rs", "says": "Names of an example.",
                            "here": "origin"})
        self.crate("names", {"LICENSE": MIT, "src/names.rs": "// Names of an example.\n"}, features=("html",),
                   linked=WINDOWS + LINUX)
        for linked, building, says in [
                (LINUX, (), r"^names 1\.0\.0: its feature html is on for Windows, Linux, and origin, which has the notices of "
                            r"what it adds, isn't there for Windows$"),
                ((), LINUX, r"^names@1\.0\.0: src/names\.rs has something from origin, which has no entry: [^\n]*$")]:
            self.crate("origin", {"LICENSE": MIT.replace("Ada", "Ben")}, linked=linked, building=building)
            with self.subTest(linked=linked):
                self.refused(says)
            self.crates.pop()
        self.crate("origin", {"LICENSE": MIT.replace("Ada", "Ben")})
        self.assertIn('names 1.0.0, with its feature html for Windows, Linux, src/names.rs: "Names of an example." (origin)',
                      notices.flat(self.make()))

    def test_a_feature_of_a_build_tool_counts_when_something_of_the_tool_goes_into_the_programs(self):
        files = {"LICENSE": MIT, "tables-1/names.c": "/* Names of an example. */\nint names;\n"}
        self.crate("tables", files, linked=(), building=LINUX, features=("names",))
        entry = {"crate": "tables@1.0.0", "feature": "names", "file": "tables-1/names.c", "says": "Names of an example."}
        carries = {"crate": "tables", "where": ["tables-"], "what": "Tables."}
        self.row("carries", carries)
        self.row("origin", entry)
        self.assertNotIn("Names of an example.", self.make())
        self.write("build.toml", 'tables = "1"\n')
        self.write(f"{notices.KEPT}/tables/LICENSE", MIT.replace("Ada", "Ben"))
        carries |= {"folders": ["tables-{}/"], "part": "Tables", "built": [{"file": "build.toml", "pattern": 'tables = "(.+)"'}]}
        part = {"name": "Tables", "licence": "MIT", "source": "https://example.org/tables", "texts": ["tables/LICENSE"],
                "copyright": ["Copyright (c) 2020 Ben Example"],
                "read": [{"crate": "tables", "file": "tables-1/names.c", "pattern": "int names"}]}
        for here in ({}, {"here": "Tables"}):
            self.write(notices.LIST, "")
            for table, row in [("carries", carries), ("part", part), ("origin", entry | here)]:
                self.row(table, row)
            if not here:
                self.refused(r"^tables 1\.0\.0: its feature names is on for Linux, and adds what tables-1/names\.c has there: "
                             r"'Names of an example\.'\. \S+ has to say which entry has the notices of that$")
        self.assertIn('tables 1.0.0, with its feature names for Linux, tables-1/names.c: "Names of an example." (Tables)',
                      self.make())

    def test_a_comment_that_names_another_licence_has_to_be_known(self):
        blur = "// Based on https://example.org/blur\n// Licensed under 'Simplified BSD License'.\nfn blur() {}\n"
        files = {"LICENSE": MIT, "src/blur.rs": blur, "src/wave.rs": blur.replace("blur", "wave")}
        self.crate("filters", files)
        self.refused(r"filters 1\.0\.0: src/blur\.rs .*'Simplified BSD License'(.|\n)*src/wave\.rs")
        # A sentence of it in the list will do, and so will a part that reads it. Neither speaks for another comment, or for
        # the same one in another crate.
        self.entry('[[origin]]\ncrate = "filters"\nfile = "src/blur.rs"\nsays = """\nBased on https://example.org/blur'
                   "\n// Licensed under 'Simplified BSD License'.\"\"\"")
        self.refused(r"^filters 1\.0\.0: src/wave\.rs [^\n]*$")
        self.write("packaging/notices/texts/wave/LICENSE", MIT.replace("Ada", "Ben"))
        self.part(name="Wave", version="2", copyright=["Copyright (c) 2020 Ben Example"], texts=["wave/LICENSE"],
                  read=[{"crate": "filters", "file": "src/wave.rs", "pattern": r"example\.org/wave", "is": "2"}])
        self.assertIn("Copyright (c) 2020 Ben Example", self.make())
        self.crate("sounds", files)
        self.refused(r"^sounds 1\.0\.0: src/blur\.rs [^\n]*\nsounds 1\.0\.0: src/wave\.rs [^\n]*$")

    def test_a_copyright_line_does_not_speak_for_the_licence_beside_it(self):
        """The line is printed. That the text of the licence is here too has to be looked at."""
        said = "// Copyright 2020 Ida Example\n// Use of this is governed by a BSD-style license, see LICENSE.odd\n"
        self.crate("spoken", {"LICENSE": MIT, "src/a.rs": said, "tables.py": said.replace("//", "#")})
        asked = r"names a licence that isn't the crate's: '[^\n]*a BSD-style license[^\n]*"
        self.refused(rf"^spoken 1\.0\.0: src/a\.rs {asked}\nspoken 1\.0\.0: tables\.py {asked}$")
        self.write(f"{notices.KEPT}/odd/LICENSE", TEXTS["BSD-3-Clause"])
        self.part(name="Odd", version="2", licence="BSD-3-Clause", copyright=["Copyright 2020 Ida Example"],
                  texts=["odd/LICENSE"], read=[{"crate": "spoken", "file": "src/a.rs", "pattern": "LICENSE.odd", "is": "2"}])
        self.assertIn("\nOdd 2 (BSD-3-Clause): Windows, Linux, macOS\n    Copyright 2020 Ida Example\n", self.make())

    def test_a_licence_is_known_by_what_comments_call_it(self):
        for said in ("Apache 2.0", "BSD-3-Clause", "a 3-clause BSD thing", "a BSD-style licence", "BSD license",
                     "the Boost Software License", "CC0", "Creative Commons", "in the public\n * domain", "Public Domain",
                     "GPLed", "LGPL", "(AGPL)", "the GNU General Public License", "ISC", "MIT", "MPL-2.0",
                     "Mozilla Public License", "OFL", "SIL Open Font Licence", "The Unlicense", "wide (Zlib)",
                     "the zlib license", "original license: see [3]", "Licensed under curl", "licensed under the curl licence",
                     "Licensed under the terms of the\n * NCSA License", "sublicensing under version 2 of Odd",
                     "LICENSED UNDER CURL", "Licensed Under Odd", "License: curl", "@licence: odd", "LICENSES: CURL, ODD",
                     "distributed under the curl licence", "Under a permissive license", "RELEASED UNDER THE ODD LICENSE",
                     "under the University of Illinois/NCSA\n * Open Source License", "under the Odd 2.1 licence",
                     "available under the same terms of Odd", "used under conditions of Odd", "under the licence of curl"):
            self.crates.clear()
            self.crate("spoken", {"LICENSE": MIT, "src/a.rs": f"/* From elsewhere: {said} */\n"}, licence="")
            with self.subTest(said):
                self.refused(r"spoken 1\.0\.0: src/a\.rs names")

    def test_a_comment_about_nothing_new_is_not_asked_about(self):
        words = "RISC, the LIMIT of 0xCC0, SMPL, PROFL, CC01, ISCSI, MITM, MPLS, OFLAG, SIGPLAN, f(Format::Zlib), FreeBSD"
        files = {"LICENSE": MIT, "LICENSE-BSD": TEXTS["BSD-2-Clause"], "LICENSE-UNICODE": UNICODE,
                 "README.md": "# Unlike others, not under the GPL\n", "CHANGELOG.md": "No longer under the GPL.\n",
                 "tests/a.rs": "// From a GPL program.\n"}
        for licence, comment in [
                ("MIT OR Apache-2.0", "Licensed under the MIT license or the Apache License, Version 2.0, at your option."),
                ("MIT OR Apache-2.0", "licensed under either of Apache-2.0 or MIT"),
                ("Unicode-3.0 AND MIT", "Licensed under the terms of the Unicode License."),
                ("MIT OR BSL-1.0", "Licensed under the Boost Software License, Version 1.0."),
                ("MIT OR Apache-2.0", 'Software distributed under the License is distributed on an "AS IS" BASIS.'),
                ("MIT", "Distributed under the MIT licence, and under the terms of the MIT license. License: MIT."),
                ("MIT", "What is under the cursor. The licence is elsewhere. Thunder of the odd licence."),
                ("MIT", "Under the terms of this licence, see the file LICENSE."),
                ("", "SPDX-License-Identifier: BSD-2-Clause"),
                ("", words)]:
            self.crates.clear()
            self.crate("spoken", {**files, "src/a.rs": f"// {comment}\n"}, licence=licence)
            with self.subTest(comment):
                self.make()

    def test_a_note_is_printed_with_its_facts(self):
        self.crate("fine", {"LICENSE": MIT})
        self.write("packaging/notices/texts/other/LICENSE", MIT.replace("Ada", "Ben"))
        self.entry('[[note]]\ntitle = "The pictures"\nfacts = "They are drawn here."\ntexts = ["other/LICENSE"]')
        text = self.make()
        self.assertIn("They are drawn here.", self.notes(text))
        self.assertRegex(self.notes(text), r"(?m)^    [0-9a-f]{8}  other/LICENSE$")
        self.assertIn("Copyright (c) 2020 Ben Example", text)

    def test_a_note_about_something_that_is_gone_stops_it(self):
        self.crate("fine", {"LICENSE": MIT})
        self.write("ui/icon.svg", "<svg>round</svg>")
        self.entry('[[note]]\ntitle = "The icon"\nfacts = "It is round."\nread = [{file = "ui/icon.svg", pattern = "round"}]')
        self.make()
        self.write("ui/icon.svg", "<svg>square</svg>")
        self.refused(r"The icon: ui/icon\.svg .*round")

    def test_a_list_that_is_not_as_it_should_be_stops_it(self):
        self.crate("fine", {"LICENSE": MIT})
        carries = '[[carries]]\ncrate = "x"\nwhere = ["y/"]\nwhat = "z"\nfolders = ["y{}/"]'
        built = "built = [{file = \"z\", pattern = \"z\"}]\n"
        part = '[[part]]\nname = "x"\nlicence = "MIT"\ncopyright = []\nsource = "y"\n'
        for wrong, pattern in [("[[part]\n", "parts.toml"), ("[[prat]]\nname = 1\n", "prat"),
                               ('[[note]]\ntitle = "x"\nfacts = "y"\nfact = "z"\n', "has fact,"),
                               ('[[note]]\ntitle = "x"\n', "has no facts"), ('[[note]]\ntitle = "x"\nfacts = 3\n', "facts"),
                               ('[[note]]\ntitle = "x"\nfacts = "y"\ntexts = [3]\n', "texts"),
                               ('[[note]]\ntitle = "x"\nfacts = "y"\nread = [{file = "z", pattern = "("}]\n', "pattern"),
                               ('[[note]]\ntitle = "x"\nfacts = "y"\nread = [{crate = "z", file = "z", pattern = "z", '
                                'alike = true}]\n', "read of x has alike, which"),
                               (f'{part}read = [{{file = "z", pattern = "z", alike = true}}]\n', "read of x has alike, which"),
                               (f'{part}read = [{{crate = "z", file = "z", pattern = "z", alike = "no"}}]\n', "alike in read of"),
                               (f'{part}read = [{{file = "z", pattern = "z"}}]\npartly = "ISC"\n', "partly"),
                               (f'{carries}\npart = "z"\n', "x has folders"), (f"{carries}\n{built}", "x has folders"),
                               (f'{carries}\npart = "z"\n{built}'.replace("{}", ""), "x has folders"),
                               (f"{carries}\n{built}".replace('"z"}', '"("}'), "the pattern in built of x"),
                               (f"{carries}\n{built}".replace("file =", 'is = "1", file ='), "built of x has is,"),
                               (f"{carries}\n{built}".replace('file = "z", ', ""), "built of x .*file.*features"),
                               (f"{carries}\n{built}".replace("file", "crate"), "built of x .*file.*features"),
                               (f"{carries}\n{built}".replace("file =", 'features = "z", file ='), "built of x .*file.*features"),
                               (f"{carries}\n{built}".replace("file =", 'crate = "z", features ='), "built of x .*file.*features")]:
            self.write("packaging/notices/parts.toml", wrong)
            with self.subTest(wrong):
                self.refused(pattern)


class Encoding(MadeUp):
    def test_a_text_in_another_encoding_stops_it(self):
        self.crate("latin", {"LICENSE": MIT.replace("Ada", "Félix").encode("latin-1")})
        self.refused(r"latin 1\.0\.0: LICENSE isn't UTF-8")

    def test_a_source_in_another_encoding_stops_it_until_its_notice_is_written_down(self):
        self.crate("old", {"LICENSE": MIT, "src/old.c": QUEUE.replace("Dmitry", "Félix").encode("latin-1")})
        self.entry('[[carries]]\ncrate = "old"\nwhere = ["src/old.c"]\nwhat = "Its own C."')
        self.refused(r"old 1\.0\.0: src/old\.c isn't UTF-8")
        self.write("packaging/notices/texts/old/src/old.c.notice.txt",
                   f"Copyright (c) 2010-2011 Félix Example.\n\n{TEXTS['BSD-2-Clause']}")
        self.entry("""[[left-out]]
            crates = ["old"]
            files = ["src/old.c"]
            why = "It isn't UTF-8. Its notice is with the queue above."
            [[part]]
            name = "The queue"
            licence = "BSD-2-Clause"
            source = "https://example.org/queue"
            copyright = ["Copyright (c) 2010-2011 Félix Example."]
            texts = ["old/src/old.c.notice.txt"]
            read = [{crate = "old", file = "src/old.c", pattern = "All rights reserved"}]""")
        text = self.make()
        self.assertIn("src/old.c of old\n    It isn't UTF-8.", text)
        self.assertIn("Copyright (c) 2010-2011 Félix Example.", text)

    def test_a_text_read_in_the_wrong_encoding_before_stops_it(self):
        for garbled in ("Félix", "§ 3", "© 2020", "the holder’s"):
            self.crates.clear()
            self.crate("twice", {"LICENSE": MIT + garbled.encode("utf-8").decode("cp1252")})
            with self.subTest(garbled):
                self.refused(r"twice 1\.0\.0: LICENSE")

    def test_the_sentences_of_the_list_are_checked_too(self):
        self.crate("fine", {"LICENSE": MIT})
        self.entry('[[note]]\ntitle = "Sections"\nfacts = "Â§ 3"')
        self.refused(r"parts\.toml")
        self.write(notices.LIST, "# Félix\n".encode("latin-1"))
        self.refused(r"^packaging/notices/parts\.toml isn't UTF-8: (?!.*left-out)")  # it has to be mended

    def test_a_byte_order_mark_hides_no_comment(self):
        self.crate("marked", {"LICENSE": MIT, "src/a.rs": "\ufeff// Licensed under the Odd License, by\n// Ben Example\n"})
        self.refused(r"^marked 1\.0\.0: src/a\.rs names a licence that isn't the crate's: '// Licensed under the Odd License")
        self.entry('[[origin]]\ncrate = "marked"\nfile = "src/a.rs"\nsays = "Licensed under the Odd License, by"')
        self.refused(r"^marked 1\.0\.0: src/a\.rs goes on after 'Licensed under the Odd License, by' in line 1: ")

    def test_line_ends_and_marks_of_other_systems_are_taken_off(self):
        for end in ("\r\n", "\r"):
            self.crates.clear()
            self.crate("dos", {"LICENSE": b"\xef\xbb\xbf" + MIT.replace("\n", end).encode("utf-8")})
            with self.subTest(end):
                text = self.make()
                self.assertNotIn("\r", text)
                self.assertNotIn("\ufeff", text)
                self.assertIn("\n\nCopyright (c) 2020 Ada Example\n\nPermission is", text)


class File(MadeUp):
    def setUp(self):
        super().setUp()
        self.crate("one", {"LICENSE": MIT, "src/a.rs": QUEUE})
        self.crate("two", {"LICENSE-MIT": MIT.replace("Ada", "Ben"), "LICENSE-APACHE": APACHE}, licence="MIT OR Apache-2.0")
        self.crate("two", {"LICENSE": UNICODE}, version="0.9.0", licence="Unicode-3.0", linked=MACOS)

    def run_it(self, *arguments):
        out, err = io.StringIO(), io.StringIO()
        with patch.object(notices, "ROOT", self.root), patch.object(notices, "graph", lambda root: self.crates), \
                redirect_stdout(out), redirect_stderr(err):
            return notices.main(list(arguments)), out.getvalue() + err.getvalue()

    def test_the_order_crates_come_in_changes_nothing(self):
        text = self.make()
        self.crates.reverse()
        self.assertEqual(self.make(), text)

    def test_it_names_the_version_of_shellglow(self):
        self.assertIn("0.4.0", self.make().splitlines()[0])

    def test_every_text_named_is_there_and_every_text_there_is_named(self):
        lists, texts = self.make().split("\nTEXTS\n")
        named = set(re.findall(r"(?m)^ +([0-9a-f]{8}) ", lists))
        self.assertEqual(sorted(named), re.findall(r"(?m)^=+ ([0-9a-f]{8}) =+$", texts))
        self.assertEqual(len(named), 5)

    def test_the_check_passes_for_what_it_wrote_and_for_nothing_else(self):
        self.assertEqual(self.run_it("--check")[0], 1, "there is no file yet")
        self.assertEqual(self.run_it()[0], 0)
        file = self.root / "THIRD-PARTY-NOTICES.txt"
        self.assertEqual(self.run_it("--check")[0], 0)
        right = file.read_bytes()
        for wrong in (right.replace(b"Ada", b"Eve", 1), right.replace(b"\n", b"\r\n"), right[:-1], b""):
            file.write_bytes(wrong)
            code, said = self.run_it("--check")
            self.assertEqual(code, 1)
            self.assertIn("python3 scripts/release/notices.py", said)
        self.assertEqual(self.run_it()[0], 0)
        self.assertEqual(file.read_bytes(), right)

    def test_the_check_shows_what_differs(self):
        self.run_it()
        file = self.root / "THIRD-PARTY-NOTICES.txt"
        file.write_bytes(file.read_bytes().replace(b"Ada Example\n\nPermission", b"Eve Example\n\nPermission"))
        self.assertIn("- Copyright (c) 2020 Eve Example\n+ Copyright (c) 2020 Ada Example\n", self.run_it("--check")[1])

    def test_an_archive_that_is_not_there_says_nothing_about_the_file(self):
        self.crates[0].archive.unlink()
        code, said = self.run_it("--check")
        self.assertEqual(code, 2)
        self.assertIn("one 1.0.0", said)

    def test_a_made_up_crate_without_a_text_turns_the_check_red(self):
        self.run_it()
        self.crate("bare", {})
        code, said = self.run_it("--check")
        self.assertEqual(code, 1)
        self.assertIn("bare 1.0.0", said)

    def test_a_new_version_turns_the_check_red(self):
        self.run_it()
        self.write("Cargo.toml", '[workspace.package]\nversion = "0.4.1"\n')
        self.assertEqual(self.run_it("--check")[0], 1)

    def test_everything_that_is_wrong_is_said_at_once(self):
        for files in ({}, {"LICENSE": b"\xff"}):
            self.crates.clear()
            self.crate("bare", files)
            self.crate("bald", files)
            with self.subTest(files):
                code, said = self.run_it("--check")
                self.assertEqual(code, 1)
                self.assertIn("bare 1.0.0", said)
                self.assertIn("bald 1.0.0", said)


class Cargo(MadeUp):
    def test_a_tree_of_cargo_is_read(self):
        # Once for the programs and once for their build, serde can have other features.
        tree = "\n".join(["shellglow-core v0.1.0 (/home/someone/core)|", "serde v1.0.230|default,std", "",
                          "serde v1.0.230|default,std (*)", "serde v1.0.230|derive", "derive v2.0.0 (proc-macro)|",
                          "derive v2.0.0 (proc-macro)|full (*)", "luajit v210.7.5+63c8f1a|"])
        self.assertEqual(notices.names(tree), {("serde", "1.0.230"): {"default", "derive", "std"},
                                               ("derive", "2.0.0"): {"full"}, ("luajit", "210.7.5+63c8f1a"): set()})

    def test_a_crate_has_the_features_it_is_compiled_with(self):
        every = WINDOWS + LINUX + MACOS
        packages = [{"name": name, "version": "1.0.0", "license": "MIT", "authors": [], "source": "here",
                     "features": {"lua53": [], "lua54": ["build"], "build": []},
                     "manifest_path": f"/registry/src/index/{name}/Cargo.toml"} for name in ("lua", "tool")]

        def cargo(root, *arguments):
            if arguments[0] == "metadata":
                return json.dumps({"packages": packages})
            asked = dict(zip(arguments[2::2], arguments[3::2]))
            chosen = "lua53" if asked["--target"] == LINUX[0] else "lua54"
            tree = [("lua v1.0.0", chosen)] if "no-proc-macro" in asked["--edges"] else [
                ("lua v1.0.0", f"{chosen},build"), ("tool v1.0.0", asked["--target"])]
            return "\n".join(asked["--format"].replace("{p}", package).replace("{f}", features) for package, features in tree)
        self.write("Cargo.lock", "".join(f'[[package]]\nname = "{p["name"]}"\nversion = "1.0.0"\n' for p in packages))
        with patch.object(notices, "cargo", cargo):
            lua, tool = notices.graph(self.root)
        self.assertEqual((lua.linked, lua.building, tool.linked, tool.building), (set(every), set(), set(), set(every)))
        self.assertEqual(lua.features, {(target, "lua53" if target == LINUX[0] else "lua54") for target in every})
        self.assertEqual(tool.features, {(target, target) for target in every})
        self.assertEqual(lua.offers, {"lua53", "lua54", "build"})

    def test_a_line_it_does_not_know_stops_it(self):
        with self.assertRaisesRegex(notices.Refused, "warning"):
            notices.names("warning: something new")

    def test_a_crate_from_elsewhere_is_not_taken_for_shellglows_own(self):
        for place in ("/home/someone/vendor/other", "https://example.org/other?rev=0123456#0123456", "registry `mine`"):
            with self.subTest(place), self.assertRaisesRegex(notices.Refused, r"other 0\.1\.0"):
                notices.names(f"other v0.1.0 ({place})|")

    def test_the_six_targets_are_deny_tomls(self):
        self.assertEqual(sorted(notices.targets(notices.ROOT)), sorted(WINDOWS + LINUX + MACOS))


class Repository(unittest.TestCase):
    """The repository's own list, as far as it can be checked without the crates' archives."""

    # The features that would add something from elsewhere to a crate, found by reading the crates.
    ADDING = {"digest": "dev", "icu_segmenter": "lstm", "libm": "unstable-public-internals", "lock_api": "serde",
              "mlua-sys": "lua51 lua52 luajit luau", "num-bigint": "serde", "png": "unstable", "quick-xml": "escape-html",
              "read-fonts": "agl", "smol_str": "serde", "tray-icon": "ksni"}

    def setUp(self):
        self.rows = notices.load(notices.ROOT)
        lock = tomllib.loads((notices.ROOT / "Cargo.lock").read_text(encoding="utf-8"))
        # An entry names a crate at one version, or at any.
        self.locked = {name for p in lock["package"] for name in (p["name"], f"{p['name']}@{p['version']}")}

    def reads(self):
        return [(entry, read) for entry in self.rows["part"] + self.rows["note"] for read in entry.get("read", [])]

    def wrong(self):
        """The entries that name a version the repository doesn't use."""
        named = [c for row in self.rows["crate"] for c in row["crates"]] + [row["crate"] for row in self.rows["origin"]]
        named += [read["crate"] for _, read in self.reads() if "crate" in read]
        found = [c for c in named if c not in self.locked]
        for entry, read in self.reads():
            if "crate" not in read:
                text = notices.plain((notices.ROOT / read["file"]).read_bytes())
                if said := notices.differs(text, read, entry.get("version", "")):
                    found.append(f"{read['file']} {said}")
        return found

    def test_the_versions_named_are_the_ones_in_use(self):
        self.assertEqual(self.wrong(), [])
        read = {(part.get("name"), read.get("crate", read["file"]).split("@")[0]) for part, read in self.reads()}
        for name, where in [("Lua", "lua-src"), ("BoringSSL, OpenSSL and fiat-crypto", "ring"),
                            ("The Rust standard library", "rust-toolchain.toml"),
                            ("The pictures of Slint's Fluent widgets", "i-slint-compiler"),
                            ("The WiX dialogs", "packaging/windows/build.ps1"),
                            ("The AppImage runtime", "packaging/linux/appimage.sh")]:
            self.assertIn((name, where), read)

    def test_every_window_is_where_its_style_is_looked_for(self):
        workspace = tomllib.loads((notices.ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
        self.assertEqual([member for member in workspace["members"] if not member.startswith("crates/")], [])
        built = next(row for row in self.rows["carries"] if row["crate"] == "i-slint-compiler")["built"]
        self.assertEqual([step["file"] for step in built], ["Cargo.toml", "crates/*/Cargo.toml", "crates/**/*.rs"])

    def test_the_packages_have_the_features_that_are_looked_at(self):
        """cargo tree says what cargo build compiles, as long as neither is told of a crate or a feature."""
        for recipe in (".github/workflows/packages.yml", ".github/workflows/windows.yml", ".github/workflows/macos.yml",
                       "packaging/arch/PKGBUILD"):
            text = (notices.ROOT / recipe).read_text(encoding="utf-8")
            builds = re.findall(r"^[^#\n]*\bcargo (?:build|b|rustc|install --path)\b(.*)$", text, re.MULTILINE)
            with self.subTest(recipe):
                self.assertEqual([re.sub(r' --(?:release|locked|frozen|jobs "\$JOBS")(?!\S)', "", said) for said in builds], [""])

    def test_no_window_shows_a_picture_of_slints_that_is_left_out(self):
        # The logo has a licence of its own, and any other picture can be named by its path.
        windows = sorted((notices.ROOT / "crates").rglob("*.slint"))
        self.assertNotEqual(windows, [])
        for path in windows:
            with self.subTest(path.name):
                self.assertNotRegex(path.read_text(encoding="utf-8"), "AboutSlint|MadeWithSlint|builtin:")

    def missing(self):
        """The entries for features that aren't there. Each version in use needs its own, one that only helps to build too: a
        feature can be on for one version alone, and what is a tool today can be in the programs tomorrow."""
        there = {(row["crate"], row.get("feature")) for row in self.rows["origin"]}
        return sorted((crate, feature) for crate in self.locked if "@" in crate
                      for feature in self.ADDING.get(crate.split("@")[0], "").split() if (crate, feature) not in there)

    def test_what_these_features_would_add_has_an_entry(self):
        """While a feature is off, nothing is printed about it: the file stays as it is when its entry is gone."""
        self.assertEqual(self.missing(), [])

    def test_one_entry_less_for_a_feature_is_noticed(self):
        every = self.rows["origin"]
        for row in [row for row in every if "feature" in row]:
            self.rows["origin"] = [other for other in every if other is not row]
            with self.subTest(row["crate"], feature=row["feature"]):
                self.assertEqual(self.missing(), [(row["crate"], row["feature"])])

    def test_the_notes_say_what_can_be_read_and_no_more(self):
        """They are about the work of others, and everybody can read them: no guess, no blame, and no question of ours."""
        said = [notices.PREFACE] + [row[key] for rows in self.rows.values() for row in rows
                                    for key in ("note", "facts", "why", "what", "missing") if key in row]
        for text in said:
            own = re.sub(r'"[^"]*"', "", notices.flat(text))  # without what it quotes
            with self.subTest(own[:60]):
                self.assertNotRegex(own, r"(?i)doesn't (say|name|mention|credit)|without (saying|naming|permission|credit)|nobody"
                                         r"|(isn't|not) (known|settled|clear)|unclear|which state|infring|violat|should have"
                                         r"|open (point|question)|\?")

    def test_one_number_changed_is_noticed(self):
        for part, read in self.reads() + [(row, row) for row in self.rows["origin"]]:
            row, key = (read, "crate") if "crate" in read else (read, "is") if "is" in read else (part, "version")
            before = row.get(key, "")
            if not before or key == "crate" and "@" not in before:
                continue  # it names no version
            row[key] = after = re.sub(r"\d(?=\D*$)", lambda digit: str((int(digit[0]) + 1) % 10), before)
            found, row[key] = self.wrong(), before
            with self.subTest(read["file"]):
                self.assertNotEqual(found, [], f"{before} became {after}")


class Recipes(unittest.TestCase):
    """Every package has the file, in the folder where it has LICENSE."""

    # The recipe of each package, and how it takes FILE from the top of the repository. The group is where to.
    TAKES = {
        "the .deb": ("crates/shellglow-ui/Cargo.toml", r'^ +\["\.\./\.\./FILE", "(.+)", "644"\],$'),
        "the .rpm": ("crates/shellglow-ui/Cargo.toml", r'^ +\{ source = "FILE", dest = "(.+/)FILE", mode = "644" \},$'),
        "the installer": ("packaging/windows/shellglow.wxs", r'^ +<Component Id="\w+" Guid="[0-9a-f-]{36}"(.*)>\n'
                                                             r' +<File Id="\w+" Source="\.\./\.\./FILE" KeyPath="yes" />$'),
        "the portable copy": ("packaging/windows/build.ps1",
                              r'^Copy-Item (?:.+, )?\.\.\\\.\.\\FILE(?:, .+)? "(\$stage\\.+)"$'),
        "the AppImage": ("packaging/linux/appimage.sh", r'^install -m 644 FILE "(\$app/.+/)FILE"$'),
        "the Flatpak": ("packaging/flatpak/io.github.acebear17.Shellglow.yml",
                        r"^ +- install -Dm644 -t (/app/\S+) (?:\S+ )*usr/share/doc/shellglow/FILE(?: \S+)*$"),
        "the Arch package": ("packaging/arch/PKGBUILD", r'^ +install -Dm644 FILE "(\$pkgdir/.+/)FILE"$'),
        "the disk image": ("packaging/macos/bundle.sh", r'^install -m 644 FILE "(\$app/.+/)FILE"$'),
    }

    def test_every_recipe_takes_the_file_to_where_the_license_goes(self):
        for package, (recipe, takes) in self.TAKES.items():
            text = (notices.ROOT / recipe).read_text(encoding="utf-8")
            license, ours = (re.findall(takes.replace("FILE", re.escape(file)), text, re.MULTILINE)
                             for file in ("LICENSE", notices.FILE))
            with self.subTest(package):
                self.assertEqual(len(license), 1, f"{recipe} takes LICENSE in a way this test doesn't know")
                self.assertEqual(ours, license)


if __name__ == "__main__":
    unittest.main()
