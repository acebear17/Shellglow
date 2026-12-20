# AI access {#ai}

AI access lets an AI program, such as Claude Code, Claude Desktop, Codex, Cursor or VS Code, work with your hosts through Shellglow. It is off until you turn it on, and you stay in control: nothing is allowed until you give a rule, and you can stop everything at once.

Open the **AI access** page from the bar on the left. When it is on, the bar reads **AI access: on**, with a count of the questions waiting for you.

#### What an AI program can do

With your permission, an AI program can:

- list your hosts and the open sessions, and read what a terminal shows;
- run a command, type into a session, or run a snippet;
- open and close sessions, and start or stop port forwards;
- list, read, write, send, fetch and delete files on a host.

These come in three kinds: tools that only look, tools that act (commands, typing, sessions, forwards) and tools that move or remove files. A tab an AI program has used is marked **Used by** with the program's name.

#### What it can never do

- Read your passwords, keys or anything in the [vault](#vault). A call that names a saved secret is refused, and after the third such call AI access turns itself off.
- Read private keys, password stores and system secrets on a host: **Private keys, password stores and system secrets are always refused.**
- Do anything while Shellglow is locked.

Turn AI access on with **Turn on** at the top of the page, then [connect a program](#ai-connect) and [give it rules](#ai-rules).

@index: AI access; AI programs; MCP; assistants; what AI can do; Claude; Turn on

## Connecting an AI program {#ai-connect}

1. On the **AI access** page, press **Add an AI program**.
2. Under **Found on this computer**, press **Connect** beside the program. Shellglow writes itself into that program's settings.
3. Let the program load Shellglow, as Shellglow then tells you.

What each program needs before it loads Shellglow:

- **Claude Desktop** and **LM Studio** need to be restarted: quit them fully and open them again. Closing the window isn't enough for programs that stay in the system tray, such as Claude Desktop: quit it from the tray too. On macOS, that is the menu bar.
- **Cursor**, **Windsurf** and **VS Code** need their window reloaded (in VS Code, the command **Developer: Reload Window**), or closed and opened again.
- **Claude Code**, **Codex** and **Gemini CLI** need a new session: one already running doesn't see Shellglow.

Shellglow finds Claude Code, Claude Desktop, Codex, Cursor, Gemini CLI, LM Studio, VS Code and Windsurf. For any other program, use **Another program**: **Copy command** copies the command it should run, to paste into that program's settings.

Programs you connected are listed under **AI programs**, each with how far it got:

- **Set up, not connected yet**: Shellglow is in its settings, but it hasn't come in since Shellglow started. Restart the program, reload its window or start a new session, as the row says.
- **Connected**: it came in and can use Shellglow.

The page follows along while it is open: a program that comes in shows **Connected** at once, and new entries appear in the **AI Audit Log**, with no need to leave the page and come back.

Claude Code, Codex and Gemini CLI are found by their settings folder or by the program itself: on the PATH, where npm and your own installs put programs, or (Codex) inside the Codex app from the Microsoft Store. AI Assist finds them the same way.

**Disconnect** removes Shellglow from that program's settings; its old key then opens nothing.

Connecting a program that is connected already gives it a new key. If you take that back while it is being done, the program stays connected, but with the new key: Shellglow says **Still connected, with a new key**.

#### A key for each program

**Each program gets a key of its own, so it can have rules of its own.** Shellglow keeps only a fingerprint of the key. A program set up by hand, without a key, gets only the rules made for **Every AI program**.

Only programs running as you on this computer can reach Shellglow: other accounts on the same computer are turned away by the system itself, on Windows, Linux and macOS.

Assistants you use in a web browser connect another way: see [Assistants on the web](#ai-web).

@index: connect an AI program; Add an AI program; Claude Code; Claude Desktop; Cursor; VS Code; Codex; Disconnect

## Approval questions {#ai-approvals}

When an AI program wants to do something your rules say to ask about, a question appears under **Waiting for you** on the **AI access** page. If you are on another page, a banner shows it there, with **Open AI access**. If Shellglow isn't in front, the system shows a notification (turn this off with **Tell me when an AI program is waiting** in **Settings**, **AI access**). The notification names the AI program, by the name Shellglow knows it by from its key (never a name the program gives itself; **An AI program** when Shellglow can't tell), and the host, as saved in Shellglow, but never what it wants to run. It never answers anything: it only brings Shellglow forward.

Each question says who asks and where (for example **Claude Code wants to do this on web-1**), why it is asked, and shows the whole command, however long. Who asks is the name Shellglow knows the program by, from its key; if the program calls itself something else, that follows, as in **Claude Code (says: …)**, and the activity record writes it in quotes, as in Claude Code ("…"), cut to 64 characters. When the host is no longer saved, no host is named. Read it, then:

- **No** refuses it.
- **Allow once** allows this one time.
- **Always allow**, offered only for one complete command on a saved host, allows **this exact command, on this host, from this program, from now on**. A command that differs by even one character is asked again.

When the list of questions changes, the buttons wait a moment before they can be pressed, so you don't allow something by accident.

#### Always allowed

Commands you allowed for good are listed under **Always allowed** on the same page, each with **Take back**.

Questions longer than 16 KB or 400 lines are refused without asking, because nobody can check them.

@index: approval; Waiting for you; Allow once; Always allow; Always allowed; Take back; notification; questions

## Rules {#ai-rules}

Rules say what AI programs may do. They are on the **AI access** page, under **What AI programs may do**. Until there is one, nothing is shared.

To add a rule, choose:

- **Where**: **All hosts**, one group (and the groups inside it), or one host.
- **How much**: **Look only** (nothing is changed), **Ask me each time** (every change is asked about), **Ask once per session** (asked once, then the same program may use the same tool on that host until its session closes or Shellglow quits) or **Allow**.
- **For**: **Every AI program**, or one program.

Then press **Add**. Remove a rule with its bin button.

The nearest rule wins: a host's rule comes before its group's, and a group's before **All hosts**. At the same place, a rule for one program comes before one for every program. Some things are always asked about, whatever the rule: programs started from outside the system's folders, and commands that read whole folders.

#### Limits in Settings

**Settings**, **AI access** holds limits over every rule:

- **Highest AI permission**: the most any rule may give. It starts at **Ask each time**, so a rule set to **Allow** is still asked about until you raise it.
- **AI programs allowed**, **Hosts AI may reach**, **AI tools allowed** and **Kinds of AI tools allowed**. A program your organisation leaves out isn't offered under **Add an AI program**, and its calls are refused.
- **Commands AI may never run**: an asterisk stands for any text. A command is checked whole and piece by piece, so it can't be hidden inside another.
- **Folders on this computer AI may send from and fetch to**: empty means none.
- **Turn AI access off after (minutes)**: AI access turns itself off after this long.

Your organisation can only make these stricter.

@index: rules; What AI programs may do; Look only; Ask me each time; Ask once per session; Highest AI permission; Commands AI may never run; expiry

## The record {#ai-record}

Every call an AI program makes, and what it was told, is written to a record. The **AI access** page shows its newest lines under **AI Audit Log**: a tick for what went ahead, a cross for what was refused or failed, and on each line when, which program, what kind of entry it is, and the command or path.

The list beside the title chooses which kinds of entry are shown; all of them are at first. Tick or untick:

- **Came in**: an AI program asked for something, before anything was decided.
- **Allowed**: it was let through, by your rules or because you said yes.
- **Asked you**: Shellglow asked you first.
- **Refused**: your rules said no, or you did (or didn't answer in time).
- **Done**: what was allowed finished.
- **Failed or cancelled**: it went wrong, or was stopped.
- **AI access turned on, off or stopped**: AI access was switched, or **Stop everything now** was pressed.

Unticking only changes what the page shows: everything is still written to the record.

The record is the file **audit.jsonl** in Shellglow's data folder. Each line carries a fingerprint of the one before, so a line changed or removed in the middle is noticed. Shellglow checks the record when the **AI access** page opens; if it has been tampered with or moved, Shellglow shows a warning and refuses AI calls.

To keep secrets off the disk, the record never holds text an AI program typed into a session, only its length.

@index: record; audit; AI Audit Log; audit log filter; audit.jsonl; log of AI calls

## Stopping everything {#ai-kill}

To stop AI access at once, press **Stop everything now** at the top of the **AI access** page, or choose **Stop AI access** in the tray menu (on macOS, the menu of Shellglow's icon in the menu bar).

This stops every call in progress, refuses every new one, and turns AI access off. Your rules and connected programs are kept. AI access stays off until you press **Turn on** again.

If Shellglow can't save that AI use is off, for example because the disk is full, it is off all the same and a warning stays on screen. Shellglow keeps trying to save it. If you close Shellglow before then, AI use may be on again the next time it starts.

**Turn off** at the top of the page also turns AI access off, without the emergency stop. Locking Shellglow refuses all AI calls too, until you unlock.

@index: kill switch; Stop everything now; Stop AI access; turn AI access off; emergency stop

## Assistants on the web {#ai-web}

Assistants you use in a web browser can't reach programs on your computer directly. Shellglow can open a door for them, which you make reachable with a tunnel. Programs on this computer don't need this.

1. In **Settings**, **AI access**, turn on **Allow assistants on the web** (off at first; your organisation may forbid it).
2. On the **AI access** page, press **Add an AI program**, then **Turn on** beside **Assistants on the web**.
3. If cloudflared is installed, press **Open a tunnel**. The line then says the address, to add as a connector in your web assistant. Otherwise, point your own tunnel at the port shown (47821 unless you change **Port for assistants on the web**).
4. **Copy address** copies the address to give the assistant.

The address holds a key that is new each time this is turned on, so an address given out earlier stops working. Other accounts on this computer can reach the door too, but only with that key. Assistants on the web go through the same rules and questions as any program. **Turn off** closes the door.

@index: assistants on the web; web assistants; browser assistants; tunnel; cloudflared; Copy address; connector
