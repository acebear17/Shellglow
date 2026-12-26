<!-- SPDX-License-Identifier: GPL-3.0-only -->
# What each kind of place can do

Each `FileSystem` reports this through `capabilities()` (ADR 0050). **Yes** means the place is known to do it.
**No** means it is known not to, and asking for it fails with `Unavailable`. **Tried** means only trying shows:
the value starts as unknown and becomes yes or no once the server has answered. Nothing marked No is imitated.

| Capability | This computer | SFTP | FTP / FTPS | S3 | WebDAV | Azure Blob | Google Cloud |
|---|---|---|---|---|---|---|---|
| Read, write, make folder, rename, remove | Yes | Yes | Yes | Yes | Yes | Yes [13] | Yes [14] |
| Rename that never replaces, in one step | Linux and macOS: tried [8]. Windows: no [8] | Unknown [8] | No [8] | No [8] | Yes (`MOVE` with `Overwrite: F`), if the server keeps to it [12] | No [8] | No [8] |
| Resume from an offset | Yes | Yes | Yes (`REST`), except in text mode [9] | No [1] | No [10] | No [1] | No [1] |
| Random access reads | Yes | Yes | Yes, except in text mode [9] | Yes (ranges) | Yes (ranges) | Yes (ranges) | Yes (ranges) |
| Atomic replace | Yes | Tried (`posix-rename`) | No [2] | Yes [3] | No [11] | Yes [3] | Yes [3] |
| Server-side copy | Yes | No [4] | No | Yes (`CopyObject`) | Yes (`COPY`) | Yes (`Copy Blob`) | Yes (one request) |
| Native checksum | No | No [4] | No | No [5] | No | No [5] | No [5] |
| Permissions | Unix only | Yes | Tried (`SITE CHMOD`) | No | No | No | No |
| Ownership | Unix only | Yes | Tried (listing) | No | No | No | No |
| Preserve modification time | Yes | Yes | Tried (`MFMT`) | No (the server sets it) | No (the server sets it) | No (the server sets it) | No (the server sets it) |
| Symbolic links | Yes | Yes | No | No | No | No | No |
| Available space | No [6] | Tried (`statvfs`) | No | No | No | No | No |
| Multipart | No | No | No | Yes | No | Yes (blocks) | Yes |
| Conditional replace | No | No | No | No [7] | No [12] | No [12] | No [12] |

1. A multipart upload's parts (on Azure, its blocks) are kept only for one connection's life, so resuming after
   a restart is not claimed.
2. Renaming over an existing file is up to each FTP server. Before an existing file is overwritten, the
   limitation is shown. Where the server refuses, the old file steps aside under the name
   `.name.shellglow-part-old`, the new one takes its place, and then the old one goes. If the new one can't be
   put there, the old one comes back; if that fails too, the error says where it is. It is never removed first.
3. An object appears whole when its upload completes, a blob when its list of blocks is put.
4. SFTP v3 has neither. The `copy-data` and `check-file` extensions are not used.
5. ETags are not checksums (multipart and encrypted objects), so they are never reported as one (ADR 0052).
6. It would need `statvfs` or `GetDiskFreeSpaceExW`, both unsafe calls, which core does not make.
7. `If-Match` is not sent. A large object that the server copies in parts is the exception on the reading side:
   every part names the ETag of the version being copied, and the copy is given up when the object changes.
8. `FileSystem::rename_new` refuses a name that is taken everywhere, also by a link that leads nowhere. On Linux
   and macOS the system does it in one step (`renameat2`, `renamex_np`) where the file system can. The SFTP
   protocol asks for it and each server does as it likes. Elsewhere the name is looked at just before, so
   something put there in that moment may be replaced; the capability `exclusive-rename` says which it is.
9. Text mode changes line endings on the way, so a place in one file is no place in the other.
10. A file goes to the server in one request, so one that is cut off is sent again from the start. Up to
    16 MiB it is sent with its size. A larger one is sent in pieces as it is written, which a few servers refuse,
    under a hidden name beside its place, and moved there once whole.
11. Most servers keep a file out of sight until all of it has arrived, but WebDAV doesn't promise it.
12. See [When somebody else changes the file meanwhile](#when-somebody-else-changes-the-file-meanwhile).
13. Containers are the top-level folders. One is removed only once it is empty, because Azure would remove
    everything in it. A folder made here is an empty blob whose name ends in `/`.
14. Google Cloud Storage is reached through its XML API, which speaks as S3 does (ADR 0061). Buckets are the
    top-level folders. The server copies an object of any size in one request, so it is never copied in parts.

## Finishing a file

A file is written beside its place and put there once it is whole. `finish` fails when what was written there is
gone by then, rather than take the old file for the new one. Some folders on SFTP and FTP servers allow no other
name; there the file itself is written, and `writes_in_place` says so until the upload is finished or given up.

## Where a path really leads

`real_path` follows every link. This computer and SFTP can tell. S3, WebDAV, Azure and Google Cloud Storage have no links, so a path leads where it says. FTP
can't tell, so a script can't be granted one folder of an FTP server, only the whole of it (`transfer::automation`).

## What policy asks of a server's files

| What is done | What must be allowed |
|---|---|
| Writing a file, and putting it in place | uploads or changes, looked at again when it is put in place |
| Making the folders files are copied into (`make_destination`) | uploads or changes |
| Making a folder (`mkdir`), renaming | changes |
| Saving from an editor (`may_modify` before the first piece and before putting it in place) | changes |
| Removing anything, whatever it is called | removing |
| Giving up one's own unfinished upload (`discard_unfinished`) | always allowed |

## How far a file version can be trusted

| Place | Version token | `Strength` | Editor conflict detection |
|---|---|---|---|
| This computer | size, nanosecond modification time, file number | `Moderate` (`Weak` where either is missing) | `Reliable` |
| SFTP | size, modification time to the second | `Weak` | `Limited`: a same-size change within one second can't be seen |
| FTP / FTPS | size, modification time to the second | `Weak` | `Limited`, as SFTP |
| S3 | ETag, size, `Last-Modified` | `Strong`. The ETag is not a checksum. | `Reliable` |
| No date at all | size only | `None` | `Unavailable`: every save asks first |

A save from an editor (`transfer::document`) is refused as a `Conflict` when the version changed. With
`Limited` detection the editor has to say so. When a save is in place but its version can't be learned, the save is
told as `SavedUnconfirmed`, and the next one is a conflict until the file is read again.

## When somebody else changes the file meanwhile

On WebDAV, Azure Blob and Google Cloud, version 0.4.0 doesn't ask the server to refuse a save when the file has
changed. ADR 0061 decides that, and it isn't built yet. Shellglow only looks first, and a change that comes after its
last look is replaced without a word:

- The editor looks before it sends the file, not after.
- The transfer list, which also sends what was changed in another program, looks again just before it puts the file in
  place. That look compares only the size and the date to the second.
- An AI program that writes over a file doesn't look for a change at all.

| Place | Saving over a file | A new file, from the editor or the transfer list |
|---|---|---|
| WebDAV | No `If-Match` is sent. A file somebody else changed meanwhile is replaced. | Sent with `If-None-Match: *`, or above 16 MiB moved to its place with `Overwrite: F`. Whether that protects a file that came there meanwhile is up to the server. |
| Azure Blob | No `If-Match` is sent. A file somebody else changed meanwhile is replaced. | Sent with `If-None-Match: *`, which asks Azure to refuse when a blob is there. A copy is too. |
| Google Cloud | No `x-goog-if-generation-match` is sent. A file somebody else changed meanwhile is replaced. | Sent without a condition. An object that came there meanwhile is replaced. |

With two writers at once, Apache 2.4.72 (`mod_dav`) and nginx 1.26.3 both replaced a WebDAV file that came there
meanwhile. They look before the file takes its place, not in the same step, and nginx ignores `If-None-Match` on a
`PUT`. The same goes for renaming, though `exclusive-rename` is reported as yes.
