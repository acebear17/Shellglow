<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0035 — Unicode input for vault passwords and PINs

- **Status:** Superseded by [ADR 0039](0039-vault-credentials-in-nfc.md) (2026-12-12)
- **Date:** 2026-12-11
- **Relates to:** ADR 0020, ADR 0027, issue #4

## Context

Shellglow 0.1.0 derives keys from the UTF-8 bytes entered by the person. A keyboard can produce an accented letter as one code point or as a letter followed by a combining mark. Changing input processing globally would leave some people unable to open an existing vault. Shellglow also stores passwords for external systems whose input rules it does not control.

## Decision

Use Unicode NFC for newly chosen vault master passwords and PINs. Keep case, whitespace and compatibility distinctions. Apply NFC before length checks, password/PIN equivalence checks and key derivation. Use the existing locked version of the unicode-normalization crate as a direct dependency. Keep temporary credential buffers zeroising and scoped to the operation.

Treat every 0.1.0 credential as exact UTF-8 until the person explicitly changes it. Opening, backing up or restoring a vault must preserve that credential's interpretation. A new master password must not implicitly change how an existing PIN is interpreted. Track the input rule per credential in authenticated, versioned data, including the startup PIN file. A reader must reject an unsupported format before changing a vault or recording a failed PIN attempt. Before selecting the on-disk encoding, verify this behavior with an actual 0.1.0 reader, including its startup PIN cleanup behavior. If an older reader cannot safely refuse the new format, require a separate migration design.

Never transform passwords supplied to SSH, password managers or other remote services. Recovery codes retain their existing encoding.

## Alternatives and consequences

Retaining exact input everywhere gives full compatibility but leaves keyboard-dependent unlock failures. Trying both forms at unlock creates ambiguity around counted PIN attempts and can double the cost of deriving a key. The proposed explicit change preserves existing credentials and gives newly chosen credentials one interpretation.

Acceptance requires fixtures for a legacy decomposed password and PIN, equivalent NFC inputs for new credentials, mixed legacy/new credentials, recovery, failed PIN accounting and old-reader behavior. Page locking and crash-dump handling are separate OS decisions. Zeroisation alone cannot prevent paging.
