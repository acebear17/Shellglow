# Session logs {#logs}

A session log is a file holding what appeared on screen in a terminal: the commands' answers, the prompts, the messages. It's useful when you need to look back at what a server said, or show someone what happened.

What you type is never recorded as such, so passwords you type at a prompt don't end up in the log. Only what the server sends back to the screen is kept.

The **Logs** page, called **Session logs** at the top, lists every log with its session's name and the date it started, newest first. Click a log to read it in the panel on the right.

From here you can:

- record a session: see [Recording a session](#logs-record);
- search all logs at once: see [Reading and finding](#logs-find);
- keep a log from being deleted: see [Keeping a log for good](#logs-keep);
- delete logs, and choose how long they are kept: see [Removing logs](#logs-remove) and [How long logs are kept](#logs-retention).

@index: session logs; logs; terminal output; recording; Logs page

## Recording a session {#logs-record}

There are three ways to record a terminal's output.

- **Now, for one tab.** Press **Record output** in the bar above the terminal. A message says **Recording this session**, and a small red mark appears at the top right of the terminal. Press the button again to stop: **Recording stopped**.
- **Always, for one host.** Switch on **Record output** in the host's settings. Every session with that host is recorded from the start. See [Adding a host](#hosts-add).
- **Always, for every terminal.** Switch on **Log terminal output** in [Settings](#settings).

Each recording is a new file, named after the date, the time and the session. Logs go into Shellglow's data folder unless you choose another in **Terminal log folder**. With **Timestamps in terminal logs** on (it is at first), each line starts with the time it appeared.

If the space for logs is full and nothing more can be deleted, recording stops by itself. See [How long logs are kept](#logs-retention).

@index: record output; start recording; log terminal output; log folder; timestamps; red mark

## Reading and finding {#logs-find}

Click a log in the list to read it on the right. Colours and other screen codes are removed, so you see plain text. For a very long log, the last part is shown, as that's usually what you want.

To search, type in **Search in all logs** at the top of the page. After two letters or more, Shellglow looks through every log and shows each matching line on the right as:

session name, line number: the line itself

The list on the left narrows to the logs that contain your text. Upper and lower case don't matter. Up to 200 matching lines are shown; type more words to narrow it down. Empty the search box to see every log again.

You can also read the log files in any text editor: they are ordinary text files in the log folder.

@index: search logs; find in logs; Search in all logs; read log; log text

## Keeping a log for good {#logs-keep}

Logs are cleared away after a while (see [How long logs are kept](#logs-retention)). To keep an important one, press **Keep for good**, the star beside it. The star lights up, and the log's icon in the list becomes a star too.

A log marked this way is never deleted because of its age, and never deleted to make room when the space for logs is full. You can still delete it yourself.

Press the star again to unmark it. It then follows the usual rules once more.

@index: keep for good; bookmark log; star; mark log; protect log

## Removing logs {#logs-remove}

To delete a log, press **Remove** beside it. Shellglow asks **Delete … for good?** with the log's name, and reminds you that this can't be undone. Press **Delete** to confirm: the file is deleted from the disk and the log leaves the list.

Your organisation may require logs to be kept for a minimum number of days. A log younger than that can't be deleted, by you or by anyone, and Shellglow says so if you try. See [Rules from your organisation](#policies).

@index: remove log; delete log; can't delete log; minimum days

## How long logs are kept {#logs-retention}

Shellglow tidies the logs each time it starts, following these settings in [Settings](#settings):

- **Delete logs after (days)**: logs older than this are removed. It is 90 days at first; 0 keeps them forever.
- **Keep logs at least (days)**: logs younger than this are never deleted, by hand, by age or to make room. It is 0 at first, meaning they can be deleted at any time.
- **Space for all logs (MB)**: how much all logs together may take. It is 2048 MB at first; 0 means no limit.
- **When the space is full**: **Delete the oldest logs** (the first choice) makes room by removing the oldest; **Stop recording** stops instead.

Some logs are always spared:

- logs marked **Keep for good**;
- the newest log of each host, which is never deleted for its age.

If no room can be made, recording stops until you delete some logs or give them more space.

@index: retention; delete logs after; keep logs at least; space for logs; log cleanup; 90 days
