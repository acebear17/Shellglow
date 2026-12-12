<!-- SPDX-License-Identifier: GPL-3.0-only -->
# What each kind of place can do

Each `FileSystem` reports this through `capabilities()` (ADR 0050). **Yes** means the place is known to do it.
**No** means it is known not to, and asking for it fails with `Unavailable`. **Tried** means only trying shows:
the value starts as unknown and becomes yes or no once the server has answered. Nothing marked No is imitated.

| Capability | This computer | SFTP | FTP / FTPS | S3 |
|---|---|---|---|---|
| Read, write, make folder, rename, remove | Yes | Yes | Yes | Yes |
| Resume from an offset | Yes | Yes | Yes (`REST`) | No [1] |
| Random access reads | Yes | Yes | Yes | Yes (ranges) |
| Atomic replace | Yes | Tried (`posix-rename`) | No [2] | Yes [3] |
| Server-side copy | Yes | No [4] | No | Yes (`CopyObject`) |
| Native checksum | No | No [4] | No | No [5] |
| Permissions | Unix only | Yes | Tried (`SITE CHMOD`) | No |
| Ownership | Unix only | Yes | Tried (listing) | No |
| Preserve modification time | Yes | Yes | Tried (`MFMT`) | No (the server sets it) |
| Symbolic links | Yes | Yes | No | No |
| Available space | No [6] | Tried (`statvfs`) | No | No |
| Multipart | No | No | No | Yes |
| Conditional replace | No | No | No | No [7] |

1. A multipart upload's parts are kept only for one connection's life, so resuming after a restart is not
   claimed.
2. Renaming over an existing file is up to each FTP server. Before an existing file is overwritten, the
   limitation is shown.
3. An object appears whole when its upload completes.
4. SFTP v3 has neither. The `copy-data` and `check-file` extensions are not used.
5. ETags are not checksums (multipart and encrypted objects), so they are never reported as one (ADR 0052).
6. It would need `statvfs` or `GetDiskFreeSpaceExW`, both unsafe calls, which core does not make.
7. `If-Match` is not sent.

## How far a file version can be trusted

| Place | Version token | `Strength` | Editor conflict detection |
|---|---|---|---|
| This computer | size, nanosecond modification time, file number | `Moderate` (`Weak` where either is missing) | `Reliable` |
| SFTP | size, modification time to the second | `Weak` | `Limited`: a same-size change within one second can't be seen |
| FTP / FTPS | size, modification time to the second | `Weak` | `Limited`, as SFTP |
| S3 | ETag, size, `Last-Modified` | `Strong`. The ETag is not a checksum. | `Reliable` |
| No date at all | size only | `None` | `Unavailable`: every save asks first |

A save from an editor (`transfer::document`) is refused as a `Conflict` when the version changed. With
`Limited` detection the editor has to say so.
