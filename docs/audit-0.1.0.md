<!-- SPDX-License-Identifier: GPL-3.0-only -->
# 0.1.0 security and release audit

Reviewed on 2026-12-10. This records findings and verification, not a guarantee that the
software has no vulnerabilities. The implementation audit is in PR #3.

## Follow-up findings

- **AI folder-denial bypass:** POSIX paths such as `//tmp/../var/secret/x` could evade a
  refusal for `/var/secret`. The UNC interpretation retained `tmp` before the POSIX
  comparison. Refusals now interpret each root before normalising dot components,
  in direct `PermissionSet` checks. The regression failed with `Allow` before the fix
  and passes afterwards. The gate already normalises file requests before both
  permission checks and execution; this regression does not establish a gate bypass.
  Allow-list matching remains strict.
- **Release test environment:** Windows release tests ran in PowerShell without Git's
  POSIX utilities. The firewall regression failed locally with `chmod: command not
  found`. Release tests now run in Bash, as they do in regular CI.
- **Dependency-check coverage:** `cargo deny` checked x64 only, while releases also
  ship ARM64. Its target list now includes Windows and Linux on both architectures.
- **Installed GUI coverage:** release checks now render the installed Windows MSI
  and portable programs. Linux release packages must install and render on Debian
  and Fedora (x64 and ARM64), and the AppImage must render on Arch (x64), before signing.

## Review follow-up

- Expiry decisions retain the highest observed time; session renewal cannot revive an expired grant.
  Automatically authorised work stops when only permission to ask remains; a person's approval still counts.
- Downloads remove partial files on cancellation. SSH setup closes channels and listeners that are answered
  after the caller gave up. A channel request still unanswered after five minutes ends the connection only
  once nothing else uses it. What uses it is every handle to the connection and every stream opened onwards
  through it (a forward, or the way to a host behind it); a request nobody waits for any more does not.
  Ending it goes on to its end even when the answer arrives meanwhile, and one connection has at most 64
  such requests waiting.
- A database from before the rename keeps its file name, so no start can find it moved from under it.
  Where only the old database exists, journals under the new name stop startup and every file is preserved.
- PIN writes share the process lock used by temporary-file cleanup. HTTP usernames containing a colon are
  refused before listening. SVG attribute checks use XML context instead of scanning description text.
- Monitor backoff never shortens a configured interval, certificate filenames survive export, literal
  policy inventories use set lookups, and selection accessibility and missing-file error wording are corrected.
- Firewall probes have bounded input, output and process waits. Elevated changes still wait for completion
  as required by ADR 0024; abandoning a wrapper cannot safely cancel its privileged child.
- The Arch Assist failure recorded `fals` instead of `false`. Its fake terminal now feeds output synchronously
  rather than treating a millisecond timestamp as acknowledgement of the latest character.
- A remote forward on a chosen port holds incoming connections until the server agrees to listen, and
  refuses them if it says no. With a server-chosen port (0), one that arrives before the answer is processed
  is refused. A listen request still unanswered after five minutes ends the connection, so nothing the
  server opens later is kept; a channel request does so only on a connection nothing else uses.
- DHCP keeps the address a device took until it takes another, releases or declines it, or its lease ends.

## CodeQL triage

The initial scan of `main` reported 79 alerts. Locations and call sites were reviewed;
the scanner's severity alone is not evidence that production credentials are exposed.

| Alerts | Assessment |
|---|---|
| 1–30, 32–76 | Test fixtures, cryptographic known-answer vectors, or test assertions checking that synthetic secrets are absent. Alert 73 concerns a generated UUID in a test. These are not production credentials or production logging. |
| 31 | The empty default argument in the FTP command parser. It is not a built-in password: authentication compares the argument with the configured credential. |
| 78–79 | SHA-256 digests used transiently to compare incoming and configured credentials, not persisted password hashes. The vault's password derivation uses Argon2id. |
| 77 | Real legacy-protocol limitation: traditional VNC authentication requires DES. It does not provide secure transport. The client supports verified TLS and SSH tunnelling and can require encryption. Its warning about an unencrypted session comes after sign-in (before anything is shown or typed), so it does not protect the sign-in exchange itself. This warning must not be described as a false positive: it was dismissed as "won't fix", with these reasons. |

## Existing limitations

- `deny.toml` documents accepted rPGP dependency advisories under ADR 0023. The latest
  rPGP checked, 0.22.0, still requires RSA 0.9.10 and curve25519-dalek 4.1.3, so simply
  upgrading it would not remove those advisories. No advisory was added to the ignore
  list during this follow-up audit.
- Protocols explicitly supported for compatibility include unencrypted FTP, HTTP,
  Telnet, TFTP and VNC. Their warnings, opt-in operation and transport controls matter;
  supporting them is not a claim that those protocols are secure on hostile networks.
- ADR 0019 uses an Ed25519-signed checksum list for release authenticity. This is
  separate from Windows Authenticode or native package signatures.
- Memory locking, crash-dump prevention, trusted X11 forwarding, typed vault errors
  and remaining theme-token cleanup are not resolved by this audit. Architectural
  changes remain subject to the repository's ADR process.

## Verification

- The POSIX path regression was observed failing before the fix.
- All 123 access tests passed on Windows and Debian after the fix.
- Full Windows workspace tests, formatting, Clippy with warnings denied, generated
  policy verification and the unsafe-code boundary check passed.
- `cargo deny check` passed with all four release targets selected, subject to the
  existing documented advisory exceptions.
- Actionlint validated both workflows. The Windows rendering smoke check passed
  locally against the built application; release CI applies it to installed packages.
- Final CI, release trial and installed-artifact checks must pass before publishing.
