# Transfer benchmarks

Measured on 2026-12-12 with `crates/shellglow-core/examples/transfer_bench.rs`, release build, at commit `a5aff70`.

    cargo run --release --locked -p shellglow-core --example transfer_bench            # lists the scenarios
    cargo run --release --locked -p shellglow-core --example transfer_bench -- sftp-up

Each scenario ran three times, each time in a process of its own. The tables give the median, and the slowest and
fastest run where they differ by more than a tenth.

**Machine:** AMD Ryzen 7 9800X3D, 64 GB, NVMe disks, Windows 11. No other build was running.

**What the numbers are not:**

- The servers are Shellglow's own and run in the same process. Both ends share the processor, and memory counts
  both. They are not a measure of a real network or of OpenSSH.
- Nothing was compared with WinSCP or FileZilla, so nothing here says which is faster.
- Files are not flushed to the disk before the clock stops, in any scenario.
- Only Windows was measured. Small files cost much more there than the bytes in them.

## One large file

| Scenario | Size | Median | Range | Peak memory |
| --- | --- | --- | --- | --- |
| Plain read and write, without Shellglow | 1 GiB | 612 MiB/s | 199 to 652 | 14 MiB |
| This computer to itself | 1 GiB | 1965 MiB/s | 1936 to 2144 | 17 MiB |
| The same, read back and checked (SHA-256) | 1 GiB | 640 MiB/s | | 17 MiB |
| SFTP upload | 512 MiB | 328 MiB/s | | 28 MiB |
| SFTP upload, read back and checked | 512 MiB | 137 MiB/s | 128 to 142 | 29 MiB |
| SFTP download | 512 MiB | 192 MiB/s | 186 to 210 | 28 MiB |
| SFTP server to SFTP server | 512 MiB | 298 MiB/s | 262 to 301 | 33 MiB |
| FTP upload | 512 MiB | 533 MiB/s | 370 to 1092 | 18 MiB |
| FTP download | 512 MiB | 1072 MiB/s | | 19 MiB |

A local copy beats the plain one because Shellglow has the system copy the file. FTP has no encryption here. Its
upload varied too much between runs to be read closely.

## Many small files (5,000 of 4 KiB)

| Scenario | Median | Peak memory |
| --- | --- | --- |
| Copied and renamed one by one, without Shellglow | 314 a second | 13 MiB |
| This computer to itself | 560 a second | 26 MiB |
| SFTP upload | 226 a second | 31 MiB |
| SFTP download | 142 a second | 33 MiB |
| FTP upload | 406 a second | 27 MiB |

## Transfers at once (16 files of 32 MiB, SFTP download)

| At once | Median | Range | Peak memory |
| --- | --- | --- | --- |
| 1 | 173 MiB/s | 150 to 194 | 28 MiB |
| 4 | 185 MiB/s | 175 to 187 | 30 MiB |
| 16 | 173 MiB/s | 156 to 189 | 38 MiB |

## A server far away (50 ms added to every answer)

| Scenario | Median | Peak memory |
| --- | --- | --- |
| SFTP upload, 64 MiB | 15 MiB/s | 27 MiB |
| SFTP download, 64 MiB | 27 MiB/s | 29 MiB |
| SFTP upload, 200 files of 4 KiB | 12 a second | 25 MiB |

## Queue, comparison and search

| Scenario | Median | Peak memory |
| --- | --- | --- |
| Adding 10,000 jobs to a kept queue | 29 ms, and 123 ms more until all are written | 91 MiB |
| Starting again with 10,000 unfinished jobs | 117 ms | 91 MiB |
| Comparing 20,000 files a side by size, this computer | 1.6 s | 14 MiB |
| The same, this computer with SFTP | 6.3 s | 22 MiB |
| Comparing 20,000 files a side by contents, this computer | 79 s | 14 MiB |
| Searching 20,000 files, this computer | 0.5 s | 13 MiB |
| Searching 20,000 files, SFTP | 1.4 s | 21 MiB |

## What still holds it back

1. **Small files to a server far away.** 12 a second is the weakest result. Each file takes several requests that
   wait for each other (look, open, write, close, rename, date), so the distance counts several times for each.
   Sending some of them together would help most.
2. **Large files to a server far away.** The speed is set by how much may be on its way at once, not by the line.
   Uploads have less on its way than downloads. A larger or growing window would help.
3. **More transfers at once do not make large SFTP downloads faster.** They share one SSH connection. More
   connections to one server could help, at the price of more sign-ins.
4. **Comparing contents goes one pair at a time**, some 4 ms for each pair here. Reading several pairs at once
   would help on this computer and more so on a server.
5. **Checking a copy costs a full read.** An SFTP upload that is read back takes more than twice as long.

The reasons in 1 to 3 follow from how the engine works; they were not profiled one by one.

## Found by measuring

Downloading several files at once from Shellglow's own SFTP server stopped for good in some runs. The server read no
requests while an answer waited for room, and the news that there was room arrived behind those requests. It is
fixed, with a test (`sftp_answers_a_client_that_asks_far_ahead`).
