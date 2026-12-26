<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0061 — WebDAV, Azure Blob Storage and Google Cloud Storage as places for files

- **Status:** Accepted
- **Date:** 2026-12-15
- **Amended:** 2026-12-15 by [ADR 0062](0062-digest-md5-sign-in-for-webdav.md): `md-5` is added so WebDAV can sign in with Digest MD5 when the server offers nothing better.
- **Proposed amendment (2026-12-26, not accepted yet):** version 0.4.0 doesn't have the conditional saves decided below. Saving over a file sends no `If-Match` to WebDAV or Azure and no `x-goog-if-generation-match` to Google, so a change somebody else makes after Shellglow's last comparison can be overwritten. `MOVE` with `Overwrite: F` is sent, but not every WebDAV server makes it exclusive, though `exclusive-rename` is reported as yes. The decision stands and is built later. What holds until then is in [capabilities.md](../transfer/capabilities.md#when-somebody-else-changes-the-file-meanwhile).
- **Relates to:** ADR 0004 (#1 budgets), ADR 0006 and 0020 (secrets), ADR 0050 (capabilities and versions),
  ADR 0051 (transfer policy), ADR 0052 (verification), AGENTS.md "Secrets", "Dependencies"

## Context

The Files page, the transfer queue, the editor, scripts and AI access reach files through `fs::FileSystem`. Four
places implement it: this computer, SFTP, FTP/FTPS and S3. People who move from WinSCP, Cyberduck or MobaXterm
also keep files on WebDAV servers (Nextcloud, ownCloud, NAS boxes, SharePoint-style servers), in Azure Blob
Storage and in Google Cloud Storage. Today they need a second program for those.

All three run over HTTPS. Shellglow already has what they need: its own HTTP/1.1 client (`transfer::http`), TLS
with the platform verifier, dialling through proxies and jump hosts (`transfer::net`), `quick-xml`, `serde_json`,
`hmac`, `sha2`, `base64` and `ring`.

## Decisions

1. **Three new protocols, three new places.** `Protocol` gains `webdav`, `azure_blob` and `gcs`. Each is a
   `FileSystem` in `shellglow-core/src/transfer/` (`webdav.rs`, `azure.rs`, `gcs.rs`), opened in
   `engine::files` the way FTP and S3 are. The UI, MCP and scripts gain nothing protocol-specific beyond the
   host editor's fields. No new endpoint abstraction is added (ADR 0050).
2. **No new dependency.** Everything is built on the crates core already has. The HTTP client gains only what
   these servers need: methods other than GET/PUT/POST/DELETE (`PROPFIND`, `MKCOL`, `MOVE`, `COPY`) and the
   `Range` header for reads that start part-way.
3. **WebDAV** (RFC 4918), over HTTPS by default.
   - Listing is `PROPFIND` with `Depth: 1`, asking only for the properties shown (type, size, date, ETag).
     `Depth: infinity` is never sent.
   - Sign-in is Basic or Digest (RFC 7616, SHA-256 first, MD5 only when the server offers nothing else).
     NTLM, Kerberos and bearer tokens are left out. Basic over plain HTTP gets the same warning as plain FTP.
   - Rename is `MOVE` with `Overwrite: F`, which is an exclusive rename. Copying on the server is `COPY`.
   - The version token is the ETag: `Strong` unless the server marks it weak (`W/`), then the date and size,
     `Weak`. A save sends `If-Match`, so WebDAV is the first place where a conditional replace is real.
   - Reads resume with `Range`. Writes do not resume: there is no standard partial `PUT`, and vendor upload
     schemes (Nextcloud chunking v2) are left for later. `LOCK` is not used.
4. **Azure Blob Storage**, through the REST API (version pinned in one constant).
   - Containers are the top-level folders, and `/` in blob names makes folders, as S3 buckets and prefixes do.
     A host may name one container, for keys that may not list them all.
   - Sign-in is Shared Key (account name plus account key, HMAC-SHA256) or a SAS token. Microsoft Entra ID
     sign-in needs a browser flow and a registered app, and is left for its own ADR.
   - Large files go up as blocks (`Put Block`, then `Put Block List`), which is the `Multipart` capability.
     Copying on the server is `Copy Blob`, waited for while it is pending, and refused when it can't finish.
   - The version token is the ETag (`Strong`). Saves send `If-Match`, new files `If-None-Match: *`.
   - The address may be changed, for Azurite, Azure Stack and the sovereign clouds.
   - Accounts with a hierarchical namespace (Data Lake Storage Gen2) are used through the Blob API too. Their
     real folders and atomic folder renames are not used yet.
5. **Google Cloud Storage**, through its XML API, which is shaped like S3. The S3 code is shared, not copied:
   listing, ranges and multipart uploads differ in a few headers, not in shape.
   - Sign-in is either **HMAC keys** (signed as S3 Signature Version 4 with region `auto`) or a **service account
     key** (the JSON file Google gives). With the key, Shellglow signs a JWT (RS256, with `ring`), exchanges it
     at Google's token endpoint for an access token, keeps that token in zeroised memory and gets a new one
     shortly before it expires. Signing in as a Google user (`gcloud`, OAuth in a browser) is left out.
   - The version token is the object's generation (`Strong`). Saves send `x-goog-if-generation-match`.
6. **Secrets stay in the vault.** The WebDAV password, the Azure account key or SAS token, the GCS HMAC secret
   and the whole service account JSON are secrets. Hosts store references to them, never values (ADR 0020).
   Access tokens are never written anywhere and are dropped when the place closes. A SAS token, a signature or
   a bearer token never appears in an error, a log or an MCP answer: the request's query string and
   `Authorization` header are removed before any of them is formatted.
7. **Policy.** `sessions.allowed_protocols` gains `webdav`, `azure_blob` and `gcs`, and each gets a
   `sessions.disable_*` setting like `sessions.disable_s3`. An organisation that already lists the allowed
   protocols keeps them blocked until it adds them: policy can only tighten. The generated artefacts are
   regenerated in the same change.
8. **Capabilities are found, not claimed** (ADR 0050). Each place reports only what it really does. The
   expected matrix is below. `docs/transfer/capabilities.md` gets the final one.

   | Capability | WebDAV | Azure Blob | GCS |
   |---|---|---|---|
   | Resume (reads / writes) | Yes / No | Yes / No | Yes / No |
   | Server-side copy | Yes (`COPY`) | Yes (`Copy Blob`) | Yes |
   | Conditional replace | Yes, with a strong ETag | Yes | Yes |
   | Exclusive rename | Yes (`MOVE`, `Overwrite: F`) | No | No |
   | Multipart | No | Yes | Yes |
   | Native checksum | No | Content-MD5 when stored | CRC32C and MD5 |
   | Permissions, ownership, links | No | No | No |
   | Folder creation | Yes (`MKCOL`) | A marker | A marker |

9. **Tests first, without the network.** Each place is specified against recorded HTTP exchanges in
   `tests/fixtures/`, including failures: an expired token, a weak ETag, a `412` on a conditional save, a
   `Copy Blob` that stays pending. Optional tests against Azurite, a local WebDAV server and a GCS emulator run
   only when an address is given, so CI never needs them.

## Alternatives

| Alternative | Why not |
|---|---|
| GCS only through its S3 interoperability, with no protocol of its own | Works with HMAC keys today, but organisations hand out service account keys, not HMAC keys. A named protocol also lets policy treat GCS on its own. |
| Azure through the official Rust SDK (`azure_storage_blobs`) | A large dependency tree with its own async HTTP stack beside ours, and a new dependency needs an ADR anyway. The REST calls needed are few. |
| A crate for WebDAV (`reqwest_dav` and similar) | Brings `reqwest` and `hyper` beside the client core already has, for a handful of methods. |
| `rclone` as a backend for every cloud | A separate program with its own configuration and secrets outside the vault, against ADR 0020. |
| Entra ID and Google user sign-in now | Each needs a browser sign-in, registered app identities and refresh tokens kept in the vault. They are large enough for their own ADR. |

## Consequences

- Three more kinds of host can be opened on the Files page, beside a terminal, in the editor, from scripts and
  through AI access, with the same permissions and audit as the others.
- WebDAV, Azure and GCS saves are truly conditional. ADR 0050's window between checking and replacing closes
  for them, and the editor can say so.
- The HTTP client grows a little. Its first users beyond S3 test it harder, which S3 benefits from too.
- People who sign in to Azure or Google with their own account rather than a key can't use these places until
  the follow-up ADR.
- Uploads to WebDAV that are cut off start again from the beginning.
- Importers (WinSCP, MobaXterm, Cyberduck) can map their WebDAV, Azure and GCS sessions later. This ADR doesn't
  include that.
- Startup is unchanged: nothing connects until a place is opened (ADR 0004 #1).
