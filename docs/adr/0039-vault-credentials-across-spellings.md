<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0039 — Telling a new master password or PIN from one chosen with 0.1.0

- **Status:** Proposed
- **Date:** 2026-12-11
- **Relates to:** ADR 0020, ADR 0035, ADR 0036, issue #28

## Context

The PIN can't be the master password, nor the other way round (ADR 0020): tried in the wrong field, one must not open what the other opens.

ADR 0035 uses a newly chosen master password or PIN in Unicode NFC, and keeps one chosen with Shellglow 0.1.0 exactly as it was typed. It doesn't say how the two are compared when one of each is in a vault. A credential chosen with 0.1.0 is known only by the hardened form of the bytes typed then: it can't be normalised, because it can't be read.

As first built, the new credential was compared in three forms: as typed, in NFC and in NFD. A 0.1.0 credential typed partly composed and partly not (`é` once as one character and once as `e` and an accent), or with a character that only stands for another, is none of those three. A new master password that is the same text as such a PIN was accepted.

## Decision

When a new master password is chosen and the vault's PIN is one chosen with 0.1.0, or a new PIN is chosen and the master password is one chosen with 0.1.0, the new one is tried against the old in **every way its text can be written** that Unicode holds to be the same text (canonically equivalent): each accented letter as one character or as a letter and its marks, marks that don't interact in either order, and the characters that only stand for another (such as U+212B for U+00C5). If any of them is the old credential, the new one is refused as before.

Each way costs one hardening, which takes seconds on purpose. So the number is capped at **32**. The ways are found a character at a time, so a text longer than 256 characters once decomposed isn't gone into either. A new credential that can be written in more ways than that, or is longer than that, is refused with a reason of its own: choose the other credential again first (or turn the PIN off), or choose one with fewer accented letters. Once both are chosen with this Shellglow both are in NFC and one comparison is enough, so the cap is never met again.

Nothing else of ADR 0035 changes. Opening a vault still tries a 0.1.0 credential exactly as typed, and only that.

The ways of writing are made in memory that is wiped and never grown, from the Unicode tables alone; the library's own normalising functions keep working copies in memory of theirs that nothing wipes, and are no longer used for a credential.

## Consequences

- Choosing a master password or PIN beside a 0.1.0 one with accented letters in the new one takes longer: up to 32 hardenings, off the window's thread. With no such letters it is one, as before.
- Five letters with one accent each are 32 ways and pass; six are refused. A short text with several accents on one letter can also be refused. The refusal says what to do, and doing it once ends it for that vault.
- The refusal is safe in both directions: nothing is accepted that wasn't compared in full.
- Characters that look alike but aren't the same text to Unicode (compatibility forms, other scripts) are still different, as ADR 0035 decided.

## Alternatives

- **The three forms only.** What was built first; misses the mixed case above.
- **No cap.** The ways multiply with every accented letter: twelve are 4096 hardenings, hours of work a person would take for a hang.
- **Asking for the old credential and normalising it.** A PIN change can't ask for the master password's text (ADR 0036), and the person may not have the other one at hand. Where they do, choosing it again is what the refusal asks for.
- **Refusing every new credential with accented letters beside a 0.1.0 one.** Simpler, and turns away what can be compared in a second.

## Acceptance

Tests in `shellglow-core`: `secrets/credtext.rs` (NFC and NFD made here equal the library's for every Unicode scalar value and for sequences; every way of writing is found; the cap; buffers never grow) and `secrets/vault_0_1_0_tests.rs` (a PIN and a master password made by the 0.1.0 code itself, typed half composed, are told from a new credential typed three other ways; over the cap is refused and changes nothing; choosing the other again lets it through).
