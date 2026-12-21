# ADR 0021 — Amendments to ADRs 0002–0008: AI access, renderer, unsafe code and updates

- **Status:** Accepted
- **Date:** 2026-12-06
- **Amends:** ADR 0002 #2, ADR 0003 #2 and #4, ADR 0004 #2, ADR 0005 B3, ADR 0006 P1/P3/P5, ADR 0008 #2
- **Amended:** 2026-12-20 — R12 to R15 added: autonomy profiles, limits, where AI programs work, and one owner of a terminal's input. They amend ADR 0003 #4, ADR 0004 #2, ADR 0013 and ADR 0016 #2; R2 and R3 carry a note each.
- **Related:** ADRs 0016, 0018 (Windows AI pipe), 0019 (updates), 0020 (vault); for R12 to R15 also ADRs 0010, 0011, 0013, 0037, 0038 and 0063

## Context
Several decisions in ADRs 0002–0008 changed once the app was built and measured. This ADR records each change; the ADR it amends carries a note pointing here.

**Amended 2026-12-20:** R12 to R15 are new. AI access had rules that say what a program may do, and a question for each change. People asked for three more things: to choose how often they are asked, to see what a program does while it does it, and to step in. R12 to R15 record how. They are about AI access only; AI Assist (ADR 0032) is unchanged.

## Decisions

### R1 — AI access from the web (amends ADR 0003 #2)
- The build's web door (ADR 0016 #4: MCP over streamable HTTP on 127.0.0.1, reachable only through a tunnel the person opens) is **kept**.
- `ai_access.web_allowed` now defaults to **false**. The person can turn it on in Settings unless policy enforces false. The door itself stays off until turned on, and its key is new each time and forgotten at start-up, as built.
- ADR 0003 #2 reads: stdio bridge by default; streamable HTTP on localhost only, off by default; reaching it from outside the computer needs `ai_access.web_allowed` and a tunnel the person opens.

### R2 — Permission modes (amends ADR 0004 #2)
- Modes, strictest first: **Off**, **Read**, **Ask every time**, **Ask once per session**, **Allow**. Off, Read, Ask and Allow are the build's modes (Ask is "Ask every time").
- **Ask once per session** (new): after the person allows a call, the same AI program may call the same tool on the same host without asking again until that host's session closes or Shellglow quits. Every command-rule check, refusal and doubt of ADR 0011 still applies to every call, and the mode never goes past the policy's `ai_access.max_mode`.
- `ai_access.max_mode` gains the value `ask_once`, ordered `off < read < ask < ask_once < allow`.
- The build's **"Always allow"** standing rules (ADR 0016 #2) are **kept**. They allow one exact command, are narrower than any mode, and are listed and revocable.
- **Amended 2026-12-20:** a profile (R12) is one more limit on how far a mode goes. Under Assisted, neither an "Ask once per session" yes nor a standing rule answers a question; under Semi-autonomous, an Allow rule counts as Ask once per session. The modes and their order are unchanged.

### R3 — Tool tiers and missing tools (amends ADR 0003 #4)
| Tier | Tools |
|---|---|
| **read** | `list_hosts`, `list_sessions`, `read_terminal`, `list_files`, `read_file`, `list_forwards`, `list_snippets` |
| **act** | `run_command`, `send_input`, `run_snippet`, `start_forward`, `stop_forward`, **`open_session`** (new), **`close_session`** (new) |
| **transfer** | `write_file`, **`upload_file`** (new), **`download_file`** (new), **`delete_file`** (new) |
- Act and transfer tools never run in Read mode and are asked about in both Ask modes (ADR 0003 #4).
- Remote paths follow the grant's path rules. The local side of `upload_file` and `download_file` must be inside a folder listed in the new setting `ai_access.local_folders` (default empty, so refused).
- New policy key `ai_access.allowed_tiers` (`read`, `act`, `transfer`; default all three). Policy can only remove tiers.
- **Amended 2026-12-20:** no tool is added, and none changes what it takes or returns. `run_command` and `run_snippet` can also be shown while they run (R14). `open_session` gives the program a terminal of its own, `send_input` reaches only a terminal the program holds, and `close_session` on a terminal the person holds is always asked about (R15).

### R4 — Renderer (amends ADR 0002 #2)
- The **software renderer stays the only shipped renderer.** The build measured 115 ms to first frame with it, against 1,461 ms with FemtoVG; Skia was never measured.
- Skia is evaluated under the **Skia evaluation specification** below. Shellglow switches only if every gate passes on every reference machine **and** the benefit criterion is met. The result goes to the maintainer as a `Proposed` amendment; nothing changes before the maintainer accepts it.

### R5 — Terminal drawing (amends ADR 0008 #2)
- One Slint `Image` per terminal row (0.13 ms per keystroke measured) is accepted in place of one image for the whole grid. The ADR 0004 #1 budgets remain the acceptance tests.

### R6 — Company accent (amends ADR 0005 B3)
- B3 is replaced by the behaviour as built: a company accent with too little contrast is darkened or lightened until it reaches 4.5:1 against the background.

### R7 — Bitwarden (amends ADR 0006 P1, P3, P5)
- Bitwarden is a fifth `SecretProvider` adapter, read through its official CLI `bw` as built (ADR 0015). P5's enable / disable / require policies cover it like the other providers.

### R9 — One crate for unsafe code (follows from ADR 0002 #5 as amended and ADR 0018)
- The Windows AI-pipe access list (`shellglow-mcp/src/owner_only.rs`, ADR 0018) moves into `shellglow-osbind`, so `shellglow-osbind` is the only crate with `unsafe` code. Behaviour is unchanged. **Amended 2026-12-12 (ADR 0056):** it also starts the contained process that scripts run in. **Amended 2026-12-13 (ADR 0034):** on Windows it also answers an installer that needs Shellglow closed.

### R10 — AI bridge program name (ADR 0003 #2)
- The bridge is the separate program `shellglow-mcp` (as built), not a `shellglow mcp` subcommand.

### R11 — In-app updates (ADR 0004 M6)
- ADR 0019 is the updater ADR 0004 M6 asked for. M6's rule still applies on top of it: the built-in updater turns itself off when **any** enterprise policy is present or the install is the **per-machine** MSI; unmanaged per-user installs update themselves. **Amended 2026-12-08:** only a policy that turns updates off (`updates.check` = false from any policy source, managed or recommended) stops the updater, with the per-machine MSI; a policy about anything else leaves updates as they are (the person asked for this: "only an org policy that blocks updates should block updates"). **Amended (ADR 0063):** only managed policy stops the updater; a recommended value starts updates off, and the person may turn them on.

### R12 — Autonomy profiles, and raising one for a while (added 2026-12-20; amends ADR 0004 #2 and ADR 0016 #2)
- **Three separate things.** *Rules* say what an AI program may do (ADR 0004 #2, R2, R3, ADR 0016). A *profile* says how often a person is asked within the rules. *Where programs work* (R14) says what the person sees. Each is set on its own and none changes another: a profile never gives a program a host, group, tool, tier, folder, command or path its rules don't; a visible tab gives nothing more; a command run out of sight gets every check.
- **The profiles**, setting `ai_access.autonomy`, from the one that asks most:

| Profile | What it says in the window | A rule's mode counts for at most | A yes given before |
|---|---|---|---|
| **Assisted** (`assisted`) | "You review and approve actions before the AI makes changes." | Ask every time | Not used again: neither an "Ask once per session" yes nor an "Always allow" standing rule answers a question. Both are kept, and count again under another profile |
| **Semi-autonomous** (`semi`) | "The AI can perform approved routine actions independently and asks before anything outside those permissions." | Ask once per session, so an Allow rule is asked about once for a program, tool and host in a session | Used again |
| **Fully autonomous** (`full`) | "The AI can act independently within your permissions and configured safety limits." | What the rule says | Used again |

- A profile is one more limit inside the one place that decides (`PermissionSet::judge`; ADR 0016 "Why", ADR 0037 §2). The mode a rule gives is held to `ai_access.max_mode` first and to the profile second. Tools that only look are not touched by it. Every refusal and doubt of ADR 0011, every built-in refusal and every policy limit holds under all three profiles.
- **The profile that counts** for one program on one host is the person's choice; held lower by any rule that reaches that host and program and names a profile of its own (`Grant.autonomy`: like a refusal, it holds however specific another rule is, and after the rule expires); raised for a while (below); and never past the highest the organisation allows (`ai_access.autonomy` as managed policy; it can't be recommended, since a recommendation only ever makes a start stricter and everyone starts with Assisted). The window shows the profile that counts and what set it. What a program may do on a host is shown by asking the rules themselves (`PermissionSet::preview`), tool by tool, never by a second reading of them in the window. Before Fully autonomous is chosen, and before the first profile ever is, the window asks, and shows that answer under the profile asked about: for every program on every host, and for each place a narrower rule of the person's reaches (one host, one group, one program; `Core::ai_preview_at`, the rules themselves with only the profile changed). The AI access page sums up the same way what every program may do on every host (`PermissionSet::outline`). While AI access is off and it is the person's to turn on, the summary and the question say what the rules give once it is on, and say first that it is off; turned off by the organisation, they say that instead. Where `ai_access.allowed_hosts` or `ai_access.allowed_programs` names only some, they say that the lines count for those only, and name the setting.
- **Raising for a while.** A person can give one program a higher profile on one saved host for some minutes: at most `ai_access.elevation_minutes` (15 by default, never more than 60). It lifts the person's choice and a rule's own profile, never the organisation's, and it gives nothing the rules don't: where the rules give that program nothing to change on that host there is nothing to raise, and it is refused. A new one for the same program and host takes the old one's place. It is held in memory only. It ends when its time is over, when the person takes it back, when Shellglow is locked, with the kill switch, when AI access is turned off or on, and when Shellglow quits. It also ends when the program is disconnected or given a new key: whoever comes in under that name next starts where the rules say. And it ends when the rules give its program nothing to change on its host any more (the rule was removed, narrowed away or ran out) or the host is deleted, looked at when the rules change and with the tick: a rule that comes later finds no raise waiting for it. How it ended is on record under the name the host had when it was raised. An ending nobody chose (its time, the lock, Shellglow stopping everything by itself) is recorded under Shellglow's own name, and time that is over is noticed by the clock, not only at the program's next call. Taking it back stops the calls that only it allowed: also one that went ahead on a yes given earlier in the session, once the profile that counts again takes no earlier yes. Policy `ai_access.elevation_allowed` (not shown in Settings) forbids raising. A raise stands only once it is on record: where the record can't be written, it is taken back and the person is told.
- **No program sets any of this.** There is no tool for a profile, a limit, a place or an owner of a terminal. They change only in Shellglow's window, and each change is put on record (R15).
- **Compatibility.** Someone who used AI access before there were profiles (they have a rule, a connected program or a standing rule, or turned AI access on or off at some time) is marked so once (`ai.as_before`, decided when Shellglow first starts with profiles, before anything in that run can save a rule; where it can't be written down then, it is written, as found at that start, before the first rule, program or switch is saved, or that save is refused) and keeps what they had: no profile, no limits, and commands out of sight (`ai_terminals.handling` is written down as `background`). That lasts until they choose a profile: from then on they are like anyone else, with the limits of R13 at their values, and for good (`ai.as_before` is written as false, so resetting the profile later gives Assisted, not the earlier state; the rules follow the choice at once, also when that can't be written down, and then the person is told). Until then a limit counts once they set it themselves; what a managed policy limits always counts, whatever its value; what a policy only recommends does not count yet; and there is no profile to raise. Where a managed policy decides `ai_terminals.handling`, nothing is written down for the person and the policy's value is used. A rule's own profile and the organisation's highest profile apply to them as to anyone. So does R15, which is the one thing that is stricter for them than it was: a program types into a terminal the person opened only once the person shared it, where a rule that allowed `send_input` used to be enough. The window shows this as a state of its own and says what it means; it is never a fourth profile to pick. Everyone else starts with Assisted, the limits of R13 and commands shown (R14).
- **Why.** People asked to be asked less, not to give more away. Putting that into the rules (more modes, wider standing rules) would have made every rule harder to read and widened what an earlier yes covers. A limit on top keeps each rule meaning what it says.

### R13 — Limits on what a program does on its own, and pausing (added 2026-12-20; amends ADR 0004 #2)
- Each program has one meter for as long as Shellglow runs; programs without a key share one. Connecting again, opening another terminal or sending many calls at once starts nothing anew. All of this goes by the key (ADR 0016): a program that connects without its key is one of those without, with their meter, their pause and only the rules that name no program. Who wants a pause or a limit to hold for a program gives rules to programs by name, or allows only named programs (`ai_access.allowed_programs`). A new key is written where the program reads it before Shellglow keeps anything about it: where that can't be written, the program keeps the key it had, with its connections, meter and pause.
- **What counts.** Only changes (the act and transfer tiers of R3), and of those only the ones no person was asked about for that very call. A yes to the call itself isn't counted: the person was there. A question that only asked where a command should be shown (R14) is not such a yes. Looking is never counted, limited or paused.
- **The limits.** Each is a setting, and policy can only lower it:

| Setting | Default | When it is reached |
|---|---|---|
| `ai_access.window_minutes` | 15 | A window opens with the first counted change and is measured by a clock that never goes back. Once it is over, the next change that would be counted pauses the program |
| `ai_access.max_changes_per_window` | 50 | The next change that would be counted pauses the program |
| `ai_access.max_changes_per_minute` | 20 | More are refused until the minute has room again. Nothing is paused, and a refused call isn't counted |
| `ai_access.max_failures` | 3 | That many counted changes in a row that couldn't be carried out pause the program. A command that ran and returned an error did not fail; a cancelled call counts neither way; nor does a call that was told to come again in a moment (a terminal that is still connecting or being set up, a view in every place), which uses up nothing of the window or the minute either and opens no window; any change that finishes starts the count again |
| `ai_access.max_hosts` | 1 | The hosts a program has a change under way on at the same moment. Here every change counts, also one a person said yes to. A change on one host more is refused until another ends. A shell on this computer is on no host: it is never refused for this limit and takes no host's place |

- Checking, counting and starting are one step, so calls that arrive together can't pass a limit together.
- **Paused** means that every change of that program is refused, before any person is asked, and the program is told why. It can still look, and what it already started on a server goes on there. It stays paused until a person lets it go on, which is refused while AI access is off, stopped or locked. Its next change is then judged like any other, by the rules as they are at that moment, and opens a new window counted from nothing.
- A pause is kept (`ai.paused`) and outlasts a restart. Where the kept list can't be read when Shellglow starts, or isn't a list Shellglow wrote, every program starts paused: who was paused isn't known, and a person lets go on whoever should; the record says so, under Shellglow's name. Where a pause, or an answer kept about where a program works, can't be written down, it counts at once and is written again with the next tick until it is. Counts and windows aren't kept: they start anew with Shellglow.
- A person can pause a program as well (R15). Every pause, whoever made it, and every time a program is let go on, is on record.
- **Why.** Shellglow is the server and can't tell where a program's task starts or ends, so the limits go by time and number, not by task. What a person approved one at a time needs no limit; what nobody looked at does. Pausing, rather than refusing one call, makes a person look before more happens.

### R14 — Where AI programs work (added 2026-12-20; amends ADR 0003 #4)
- Setting `ai_terminals.handling`: **Background** (`background`), **Dedicated terminal** (`dedicated`, the default) or **Ask me** (`ask`). It decides what the person sees of `run_command` and `run_snippet`. It is settled after whether a call may run and never changes that, and the limits of R13 count the same wherever a call is shown.
- **`run_command` keeps its own channel.** Whatever is chosen, the command runs once, over a new SSH exec channel without a terminal, and the program gets the same answer as before: output and error output apart, the exit code, the same limits on size and time, the same cleaning of secrets.
- **Background:** no tab opens. The record shows the call.
- **Dedicated terminal:** the same run is also shown. What the command prints appears as it arrives in a **view**: a read-only tab named after the host and the program (`web-01 · Claude Code`), one for each program and host while `ai_terminals.reuse` is on, and at most eight for one program. A view for one host more is made by closing the one that has been quiet longest, never one a command still runs in; only when a command runs in all eight is the call refused. Finding or opening a view and counting its command as begun are one step, so two commands that come together can neither open two views for a host nor have one closed under them.
  - A view is not a shell. Nothing can be typed there, it has no prompt and keeps nothing between commands, a program doesn't find it among the sessions (`list_sessions`), and it can't be shared or taken over.
  - It shows what the server sent, text and colours only. Moving the cursor, setting a title, asking for the clipboard and ringing the bell are left out, so a command can't draw over what Shellglow says or reach outside the tab. A title or the like that never ends is over at the end of its line or after 1024 bytes, and text marked as hidden (SGR 8) is not let through as such, so neither hides what a command prints after it. Colours are let through as they are. Shellglow's own lines (which program runs what on which host, and how it ended) are dim, between rules, with control characters written out, and never shaped like a prompt. A command can still print text that looks like them: a terminal shows what it is sent. What ran and how it ended is in the record, which no command writes to.
  - Nothing is replayed, typed for show or run twice. A command that should be shown and can't be isn't run.
  - With `ai_terminals.keep_open` off, a view closes five minutes after its last command ended; turning it off counts for the views that are open and resting as well. A terminal is never closed for the person. A view is no session of its host: opening one says nothing about whether the host answers (ADR 0028), and closing one ends no "Ask once per session" yes (R2).
- **Ask me:** the approval question also asks where the command should work: in a tab or in the background, when policy allows both. The answer may be kept for that program on that host (`ai.places`). A kept answer stands in for the question and for nothing else: it counts for nothing while one way is chosen for everything. It is kept only for a call that then runs, and only once that it is kept is on record. Keeping one and removing one are on record. A kept answer goes with what it was about: when its program is disconnected, or its host is deleted. A yes that names no place the question offered runs nothing; nothing else is fallen back on.
- **`open_session` is not shown or hidden by this setting.** It always gives the program a real interactive terminal of its own, in a tab (R15), at most eight that it holds at a time (one that went back to the person stays open as theirs and counts no more); while `ai_terminals.reuse` is on, one it still has on that host is handed back instead of a new one. Under Ask me, when sharing is allowed and the person has a terminal open on that host that can be shared, the question offers those as well. Each is offered as sharing that terminal, by the name its pane shows, and the question says that only the program types there until the person takes over. Two that go by the same name also say which tab they are in. A terminal picked this way is never kept as an answer.
- A new tab for a program opens beside the person's and leaves the keyboard where it is, unless `ai_terminals.focus_new` is on.
- **Policy.** `ai_access.session_handling_allowed` (not shown in Settings) can remove ways of working: without `background`, every command is shown; with `dedicated` alone, each program works in a tab of its own. When the person's choice isn't allowed, the most visible way that is allowed is used (dedicated, then ask, then background). When none is, commands aren't run.
- **Why a view, and not typing into a shell.** A command typed into an interactive shell has no dependable end, exit code or separate error output, is mixed with whatever else the shell prints, depends on what the shell was left in, and can run twice when a line is echoed or sent again. Programs rely on the answer `run_command` gives, and a terminal can't give it. So the channel stays, and the person gets to watch it. The view says what it is, so that nobody takes it for a shell.

### R15 — One owner of a terminal's input (added 2026-12-20; amends ADR 0003 #4 and ADR 0013)
- **One side at a time.** A terminal listens to the person or to one AI program (`Live::hands`). That is kept where typed bytes are handed to the connection (`Live::send`, `Live::send_as`), not in the window, so it holds alike for the keyboard, pasting, dropping, snippets, macros, typing into several panes, scripts and `send_input`. Checking and sending are one step, for the person as for a program: nothing arrives after a terminal changed hands, a line the person was typing while it was handed over is either seen first (and the terminal stays theirs) or kept back whole, and two programs can't both be given one.
- **While a program holds a terminal**, what a person sends there is not sent and not kept for later. The window is told (at most every 800 ms) and offers to take over. Scrolling, selecting, copying and searching work as always. The tab says which program holds it. That is always shown (`ai_terminals.activity_marks` only governs the mark for work under way) and is apart from "Used by" (ADR 0003 #4), which stays.
- **A program types only into a terminal it holds:** one it opened with `open_session`, or one the person shared with it.
- **What a host types by itself when it connects** (its start snippet or macro, ADR 0003) is the host's set-up, not anyone's typing: it is typed whoever holds the terminal (`Live::send_setup`). Until it is done, what a program sends there is refused ("that terminal is still being set up; try again in a moment") and not kept, so nothing lands in the middle of it. Run by hand, a snippet, macro or script is the person's typing and is kept back like it.
- **Sharing is the person's act, each time.** From the terminal's tab ("Share with AI agent…"), behind a confirmation; by saying yes to the question that a `send_input` into their terminal turns into ("share this terminal with the program, and type: …"), which is asked whatever the rules allow and never offers "Always allow"; or by picking the terminal when asked where a session should open (R14). No rule, profile, raised profile or kept answer shares a terminal. What the program then types is still judged by the rules, line by line (ADR 0011). A terminal is shared only with nothing unsent on its line, so the line that typing is judged against starts anew when it is handed over; a piece the terminal refused is no part of it. Sharing a terminal from its tab ends the calls of that program that still waited about it, with their question: the person answered by sharing, and nothing that waited is typed afterwards. A call that had waited its turn at that terminal behind them is told to come again and types nothing. What a program typed on a line belongs to one turn at the terminal (`Hands::turn`, which moves with every change of hands): a piece is judged together with the rest of its line only within that turn, and the terminal types it only in the turn it was judged for (`Live::type_as`). So a line is never carried into a later turn, and never forgotten while the program still has the terminal, whichever way the terminal came to it and however quickly it changed hands. A terminal picked when asked where a session should open is handed over only while it is still the person's to share. A hand-over that can't be put on record is undone, whichever of the three ways it came by: the terminal is the person's again, and stays so until they share it anew.
- **A terminal can't be shared** when `ai_access.share_terminals` is off (policy can only turn it off); when the rules don't let that program type on that host; while the terminal asks for a password, has a full-screen program open, has something on its line that was typed and not sent, isn't connected, only shows, or typing goes to several panes; and when another program holds it. After the person took a terminal back, a program can't ask for it again: only the person shares it anew, from the tab. A line the program left unfinished there counts like one of the person's: the terminal isn't shared anew until it is sent or cleared. Nothing is typed, cleared or sent to find any of this out. Shellglow sees only what was typed last, not what the shell makes of it: a command left open over several lines (an open quote, a here-document) is not noticed.
- A program can neither type into nor close a terminal another program holds. A program closes without a question only a terminal it opened itself, and only while it still holds it: looked at and closed in one step, so one the person took back a moment before stays open. Closing a terminal the person opened is always asked about, also while it is shared with that program.
- A terminal is handed over only for a call that runs: every limit of R13 is checked first, so a yes to sharing that a pause or a limit then refuses leaves the terminal with the person.
- **What the person can do:**

| Control | Reach | What it does |
|---|---|---|
| **Pause** | One program, everywhere | Nothing of it changes anything until it is resumed (R13). It can still look |
| **Resume** | One program | Lets it go on; refused while AI access is off, stopped or locked. Its next change is judged like any other. A Resume button that has only just appeared, where Pause was a moment before or in a list that just changed shape, takes no press for as long as an approval question takes none (1.2 s), and says so; the menu and the command palette, which are opened on purpose, are not held back |
| **Take over** | One terminal | It listens to the person at once. The program's calls about it are cancelled, with any question about them. The program gets it again only when the person shares it anew. Nothing is typed, and what runs there is left alone |
| **Stop** | One program on one host; from a terminal without a host (a shell on this computer), that program everywhere, and the window says so | Its calls there are cancelled, the terminals it holds there go back to the person, and it is paused |
| **Stop everything** | Everything | The kill switch (ADR 0004 #2). It now also ends raised profiles and takes back every terminal. It needs nothing from the vault, so it works while Shellglow is locked |

- Each is at the foot of a terminal a program holds. The AI access page's list of what is going on has them too, with Stop on a call no tab shows and Pause beside a program's count of changes, so a program that works out of sight is held back without the kill switch. What only takes from a program (pausing, taking over, stopping, ending a raised profile) is never dropped, also not while Shellglow is locked; what gives it something waits for the person.
- None of these ends or undoes what already runs on a server. Shellglow closes its channel to a command it cancels; whether the server then ends the command is the server's matter, and a view says so when a command shown in it is stopped.
- **What else gives terminals back or ends things:**

| Event | What happens |
|---|---|
| AI access is turned off: by its switch, by the setting, or because it has been on for as long as policy allows | Every terminal a program holds goes back to the person. Raised profiles and the yeses of this session end |
| `ai_access.share_terminals` is turned off | Shared terminals go back to the person. A terminal a program opened stays its own |
| Shellglow is locked | Every call is refused and those running stop (ADR 0010). Raised profiles end. A terminal that is held stays held, and nothing is typed into it while locked |
| A program is disconnected, or given a new key | Its calls stop, and its terminals go back to the person at once, on record as the person's doing |
| A program's last connection has been closed for a minute, counted from when it left | Its terminals go back to the person. A connection made with a key the program no longer has counts for nothing. One that only starts its connection again in that time keeps them, so an assistant that restarts loses nothing. A terminal the person shared with a program that isn't connected goes back the same way unless it comes in. One watch for each program, however often it comes and goes |
| Shellglow quits | Who held a terminal isn't kept, and isn't written to a workspace record (ADR 0038): after a restart every terminal is the person's. A pause (R13) and a kept answer about where to work (R14) are kept; raised profiles and the yeses of the session are not |

- **The record (amends ADR 0013).** The same hash-chained file, extended and not replaced. What Shellglow does by itself about a program (taking back the terminals of one that is gone) is a `Control` line under Shellglow's own name (`shellglow`). No program is on record under a name the record keeps for someone else: one that calls itself `person`, `shellglow` or `policy` is recorded with that name in quotes (`client_name`), so nothing it does reads as the person's or Shellglow's doing. What a person does is a `Control` line: pausing, letting go on, stopping, taking over, sharing, raising a profile and its end, and a change to the profile, the limits, where programs work or whether terminals may be shared. A program reaching a limit is a `Control` line too. `Allowed` and `Approved` lines say which profile counted, and whether a command was shown in the program's tab or a session opened in a terminal the person shared. There is no new kind of line, so `pages::AUDIT_KINDS` is unchanged. What a terminal or a view shows is never recorded, and of typed text still only the length (ADR 0011).
- **Why.** Two typists in one shell produce commands nobody wrote. A lock in the window would miss snippets, macros and scripts, so it sits where the bytes leave. Sharing stays an act of the person, because a rule about a host says nothing about the one terminal somebody is working in.

### Options not taken for R12 to R15
- **Typing `run_command` into an interactive shell** in place of its own channel. It changes what the tool returns to every program that uses it, can't give an exit code or separate output dependably, and risks running a command twice (R14 "Why").
- **A profile that skips everything.** Rejected: a profile never gives more than the rules, and what is always refused or always asked about stays so.
- **Keeping who holds a terminal across a restart.** Rejected: the program may be gone, the rules may have changed, and a restored workspace opens ordinary terminals under the rules as they are then (ADR 0038). A person finds their terminals as theirs.
- **Keeping what a person types into a held terminal and sending it later.** Rejected: nothing is typed later that the person can no longer see or take back.
- **A window or workspace of their own for AI terminals.** Not built: Shellglow has no live workspace to put them in (a workspace is a saved layout). A tab can be moved to a window of its own by hand, as before.
- **A "follow output" setting for AI tabs.** Not added: the terminal's own scrolling applies, as in any tab.

## Skia evaluation specification (R4)

### Setup
- One release build with both `renderer-software` and `renderer-skia`, behind a Cargo feature `skia-eval` that is **off by default**. Shipped builds don't change.
- The renderer is chosen at run time with `SLINT_BACKEND=winit-software` or `SLINT_BACKEND=winit-skia`.
- Window sizes: 1280×820 at 100 % scale, and 3840×2160 at 200 % scale.
- Each scenario runs **30 times per renderer**, alternating renderers, after one discarded warm-up run. Report median, p95 and p99.
- Raw data and a summary go to `docs/benchmarks/renderer-skia.md`, with machine, OS, GPU, driver and Slint version.

### Reference machines
| Id | Machine |
|---|---|
| W1 | Windows 11, discrete GPU |
| W2 | Windows 11 laptop, integrated GPU |
| W3 | Windows 11 in a VM or over Remote Desktop, no GPU |
| L1 | Fedora Workstation, Wayland, integrated GPU |
| L2 | Debian stable, X11 |
| CI | The four CI targets (Windows, Arch, Debian, Fedora) |

### Scenarios
| Id | Scenario |
|---|---|
| S1 | Cold start: process launch to first frame presented (method of `tests/startup.rs`) |
| S2 | Keystroke to pixels presented on screen (through the renderer, not engine only) |
| S3 | Scroll 100,000 lines of scrollback, one page per frame, 600 frames |
| S4 | `cat` of 100 MB into one tab |
| S5 | Open and close a sheet 50 times (motion tokens) |
| S6 | Drag-resize the window for 5 s at 3840×2160 |
| S7 | 60 s idle, one connected tab |
| S8 | Resident memory after start with one idle SSH tab, and with ten |
| S9 | Size of the release binary and of each installer or package |
| S10 | Skia unavailable (W3, or the GPU driver disabled) |
| S11 | Soak: 8 h, four tabs printing output |
| S12 | Screenshots of every page in the existing screenshot scenes, at 1× and 2× |

### Gates (all must pass on every reference machine)
| Gate | Scenario | Pass when |
|---|---|---|
| G1 | S1 | p95 < 300 ms, **and** Skia p95 ≤ software p95 + 10 % |
| G2 | S2 | p99 ≤ 8.33 ms, **and** Skia p99 ≤ software p99 + 5 % |
| G3 | S3, S4 | p95 frame time ≤ 8.33 ms; no single frame > 50 ms in S4 |
| G4 | S7 | CPU ≤ 0.5 % of one core averaged over 60 s, and ≤ software + 0.2 points |
| G5 | S8 | Resident memory ≤ software + 30 MB; each idle SSH tab still < 15 MB |
| G6 | S9 | Each installer or package grows by ≤ 15 MB |
| G7 | S10 | Falls back to the software renderer by itself, first frame ≤ 500 ms, no error shown, one log line |
| G8 | S11 | No crash; resident memory grows ≤ 2 % after the first hour |
| G9 | S12 | **No visual change:** element positions and sizes identical (read through Slint's testing backend); ≤ 0.5 % of pixels differ by more than 16/255 in any channel; the terminal area identical |
| G10 | Build | Skia's prebuilt binaries are pinned by SHA-256 and fed to the build from a local file (`SKIA_BINARIES_URL=file://…`), so CI builds without network access to GitHub; `cargo deny check` passes; all four CI targets build |
| G11 | Accessibility | The NVDA and Orca checks of ADR 0007 R4 pass the same as with the software renderer |

### Benefit criterion (needed in addition to all gates)
At least one of these, on each of W1, W2 and L1:
- p95 frame time in S3 or S6 at 3840×2160 is **≥ 30 % lower** than the software renderer's;
- CPU time per frame in S3 is **≥ 30 % lower** than the software renderer's.

### Outcome
- **Any gate fails, or no benefit:** the software renderer stays. Re-run on the next Slint minor version.
- **All gates pass and the benefit is met:** a `Proposed` amendment is written to ADR 0002 #2 with the data. If the maintainer accepts: Skia becomes the default, with the winit backend's automatic fallback to software, plus a hidden policy key `ui.renderer` (`auto`, `software`) for administrators. No setting appears in the window, and nothing looks different (G9).

## Sources
- Slint winit backend, renderer selection and fallback order — https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backend_winit/
- Slint renderers (Skia's disk footprint) — https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/
- skia-bindings prebuilt binaries and `SKIA_BINARIES_URL` — https://docs.rs/crate/skia-bindings/latest
- Directive 2009/24/EC, Article 6 — https://www.legislation.gov.uk/eudr/2009/24/article/6/data.html
