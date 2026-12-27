<!-- SPDX-License-Identifier: GPL-3.0-only -->
# What each kind of place can do

Each `FileSystem` reports this through `capabilities()` (ADR 0050). **Yes** means the place is known to do it.
**No** means it is known not to, and asking for it fails with `Unavailable`. **Tried** means only trying shows:
the value starts as unknown and becomes yes or no once the server has answered. Nothing marked No is imitated.

| Capability | This computer | SFTP | FTP / FTPS | S3 | WebDAV | Azure Blob | Google Cloud |
|---|---|---|---|---|---|---|---|
| Read, write, make folder, rename, remove | Yes | Yes | Yes | Yes | Yes | Yes [13] | Yes [14] |
| Rename that never replaces, in one step | Linux and macOS: tried [8]. Windows: no [8] | Unknown [8] | No [8] | No [8] | Reported as yes, but can overwrite in a race (`MOVE` with `Overwrite: F`) [12] | No [8] | No [8] |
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
   something put there in that moment may be replaced; the capability `exclusive-rename` says which it is. WebDAV is
   the exception: it always reports yes, and whether that holds is up to the server [12].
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

A save from an editor (`transfer::document`) is refused as a `Conflict` when the comparison before it finds a change,
unless the person chose to write over it. With `Limited` detection the editor has to say so. The version is read again
once the save is in place. If it can't be learned then, the save is told as `SavedUnconfirmed`, and the next one is a
conflict until the file is read again.

## When somebody else changes the file meanwhile

Version 0.4.0 doesn't ask WebDAV, Azure Blob or Google Cloud to refuse a save over a file that has changed. ADR 0061
decides that, and it isn't built yet. Shellglow compares versions itself instead. A change it finds stops the save. But
a comparison can miss a change, and one made between the last comparison and the moment the file is in place can be
overwritten without a warning.

**What is compared, and when:**

- **The editor** compares the version there with the one it read, before it writes. Once the file is in place it reads
  the new version, to compare the next save with. That prevents nothing: a change that was overwritten stays lost.
- **The transfer list** looks at the destination when a file's turn comes, except in a folder the job has just made.
  Before putting a staged file in place, the transfer list checks the destination again if a file was already there, the
  source is at least 256 KiB, the job is a move, or the destination is this computer. A smaller new file copied to a
  server gets no such check. Direct writes and successful server-side copies skip this queue check.
- That check compares the size and the date to the second. When a job tries a file again, it can compare the version
  tag too. A file that is gone by then doesn't count as changed, nor does one of the same size with nothing else to
  compare.
- **A file edited in another program** is compared before it is handed to the transfer list and again when its turn
  comes. Then the transfer list does the above.
- **An AI program** that may change files writes without comparing versions and without a condition, also for a new file.

**What the server is asked:**

| Place | Saving over a file | A new file, uploaded | A new file, copied by the server |
|---|---|---|---|
| WebDAV | No `If-Match` is sent. A file somebody else changed after the last comparison can be overwritten. | Up to 16 MiB `PUT` with `If-None-Match: *`, above that `MOVE` with `Overwrite: F`. Whether that protects a file that came there meanwhile is up to the server. | `COPY` with `Overwrite: F`, which is up to the server too. |
| Azure Blob | No `If-Match` is sent. A file somebody else changed after the last comparison can be overwritten. | `If-None-Match: *`, which asks Azure to refuse when a blob is there. | A look, then `If-None-Match: *`. |
| Google Cloud | No `x-goog-if-generation-match` is sent. A file somebody else changed after the last comparison can be overwritten. | No condition. An object that came there meanwhile can be overwritten. | A look, then no condition. |

**What was seen on two WebDAV servers.** Apache 2.4.72 (`mod_dav`) and nginx 1.26.3 were tried with two writers at once.
Both refuse a `MOVE` with `Overwrite: F` when the name is taken already, but they look and rename in two steps, so a
file that comes in between can be overwritten. That holds for renaming as well as for uploads. On a `PUT` with
`If-None-Match: *` Apache has the same gap, and nginx ignores the condition: it overwrites a file that was there all
along. nginx also gave two different contents of one length, written within a second, the same version tag, so no
comparison can tell them apart. Other servers weren't tried.
