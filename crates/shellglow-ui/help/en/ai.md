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

#### Three things you set

Three things are set apart from each other, and none of them changes another:

- [Rules](#ai-rules) say what an AI program may do: on which hosts, with which tools, which commands and which files.
- A [profile](#ai-profile) says how often you are asked within those rules. It never allows anything the rules don't.
- [Where AI programs work](#ai-where) says what you see of it: a tab you can watch, or only the record.

The AI program plans what to do. Shellglow decides whether each step may happen, asks you when it should, and writes it down. This is not AI Assist, which only suggests what to type: see [AI Assist](#settings-assist).

#### What it can never do

- Read your passwords, keys or anything in the [vault](#vault). A call that names a saved secret is refused, and after the third such call AI access turns itself off.
- Read private keys, password stores and system secrets on a host: **Private keys, password stores and system secrets are always refused.**
- Do anything while Shellglow is locked.

Turn AI access on with **Turn on** at the top of the page, then [connect a program](#ai-connect) and [give it rules](#ai-rules).

@index: AI access; AI programs; MCP; assistants; what AI can do; Claude; Turn on; three things you set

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

How often a question comes depends on the [profile](#ai-profile). A question can also ask where a command should be shown: see [Where AI programs work](#ai-where).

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

How much a program does without being asked has limits of its own: see [Limits and pausing](#ai-limits).

@index: rules; What AI programs may do; Look only; Ask me each time; Ask once per session; Highest AI permission; Commands AI may never run; expiry

## Profiles: how often you are asked {#ai-profile}

A profile says how often Shellglow asks you before an AI program changes something. It works inside your rules: it never gives a program a host, a tool, a command or a file that your rules don't give it. Tools that only look aren't affected by it, and what is always refused or always asked about stays so.

Choose the profile in **Settings**, **AI access**, under **How much AI programs do on their own**:

- **Assisted**: You review and approve actions before the AI makes changes. Every change your rules allow is asked about. A yes you gave earlier isn't used again, neither **Always allow** nor a yes for the session. Both are kept, and count again under another profile.
- **Semi-autonomous**: The AI can perform approved routine actions independently and asks before anything outside those permissions. Commands you always allowed, and a yes given for the session, are used again. A rule set to **Allow** counts as **Ask once per session**.
- **Fully autonomous**: The AI can act independently within your permissions and configured safety limits. Rules count as they are written. The [limits](#ai-limits) say how much a program may do before it is paused.

An example: Claude Code has a rule set to **Allow** on web-01, and **Highest AI permission** is **Allow**. Under **Assisted**, each command is asked about. Under **Semi-autonomous**, the first use of a tool there is asked about, and later ones in that session aren't. Under **Fully autonomous**, none is asked about. If **Highest AI permission** is left at **Ask each time**, the rule counts as **Ask me each time** under all three.

Before **Fully autonomous** is chosen, Shellglow asks, and shows what would then go ahead without asking, what would still be asked about, what stays refused, and the limits. Where a rule of yours is for a single host, group or program, it says what the profile comes to there. The first profile you ever choose is asked about the same way, whichever it is.

The same page sums up, under **Permissions**, what every AI program may do on every host. While AI access is off, that summary and the question above still say what your rules give, and say first that it is off. Where **Hosts AI may reach** or **AI programs allowed** names only some, they say that the lines count for those only.

#### The profile that counts

For one program on one host, the profile you chose counts, with three exceptions:

- A rule that reaches that host and program can name a profile of its own. The lower of the two then counts, also when a nearer rule names none.
- You raised it for a while (see below).
- Your organisation can set the highest profile. Nothing goes past it.

A terminal an AI program holds says at its foot which profile counts there. So does the question before you share a terminal with a program.

#### Raising a profile for a while

**Raise for a while…** gives one program a higher profile on one saved host, for some minutes. The longest time is **Raise a profile for at most (minutes)** in **Settings**, **AI access**: 15 minutes at first, and never more than 60.

- It still gives nothing your rules don't, and it never goes past your organisation's highest profile. Where your rules give the program nothing to change on that host, there is nothing to raise, and Shellglow says so.
- Raising again for the same program and host takes the place of the earlier one.
- It ends by itself when the time is over. It also ends when you press **End now**, when Shellglow is locked, with **Stop everything now**, when AI access is turned off or on, when the program is disconnected or connected again with a new key, when your rules no longer give the program anything to change on that host, when the host is deleted, and when Shellglow quits.
- **End now** also stops the calls that went ahead only because of it.

Your organisation can forbid raising.

#### If you used AI access before

If you used AI access before there were profiles, nothing changes by itself. Your rules count as they did: no profile, no limits, and commands run out of sight (**AI session handling** is set to **Background**). Shellglow says so until you choose a profile. Once you choose a profile, everything counts as for anyone else: the profile, and the [limits](#ai-limits) at their values in **Settings**. Until then a limit counts only once you set it yourself. What your organisation limits always counts. Choosing a profile ends this for good, so Shellglow asks before the first one is chosen: you can change the profile later, but not go back to having none.

One thing is the same for everyone, also if you used AI access before: an AI program types into a terminal you opened only after you [shared](#ai-share) it.

If you start using AI access now, you start with **Assisted**, the limits at their defaults, and commands shown in a tab.

@index: profile; autonomy; Assisted; Semi-autonomous; Fully autonomous; How much AI programs do on their own; Raise for a while; End now; asked less often

## Limits and pausing {#ai-limits}

Limits bound how much an AI program does without you. They count only changes you weren't asked about: a change you said yes to isn't counted. Looking is never counted, limited or paused.

Each program is counted on its own, for as long as Shellglow runs. Programs set up by hand, without a key, are counted together.

The limits are in **Settings**, **AI access**, under **Limits**. Press **Change…** beside **Limits on working alone** to see and set them:

- **Time an AI program may work on its own (minutes)**: 15 at first. It starts with the first change you weren't asked about. Once it is over, the program is paused at its next such change.
- **Changes an AI program may make in that time**: 50 at first. After that many, the program is paused at its next one.
- **Changes an AI program may make in a minute**: 20 at first. More are refused until the minute has room again. The program isn't paused.
- **Failed changes in a row before an AI program is paused**: 3 at first. A change that couldn't be carried out counts. A command that ran and reported an error doesn't. Nor does a program that was told to try again in a moment, for example while its terminal is still connecting: that uses up nothing.
- **Hosts an AI program may change at once**: 1 at first. While it changes something on that many hosts, a change on another host is refused. For this limit, changes you said yes to count too. A terminal on this computer is on no host: typing there is never refused for this limit, and takes no host's place.

Your organisation can only make these stricter.

#### Paused

A paused program can't change anything: each change is refused before you are asked, and the program is told why. It can still look. What it already started on a server goes on there.

A program is paused when it reaches a limit, when you press **Pause**, or when you press **Stop** for it on a host. It stays paused until you press **Resume**, also after Shellglow is closed and opened again. **Resume** isn't possible while AI access is off or Shellglow is locked.

After **Resume**, the program's next change is judged by your rules as they are then, and the time and the count start again from nothing. The counts also start again when Shellglow is opened again; a pause doesn't end that way.

@index: limits; paused; Pause; Resume; time an AI program may work on its own; changes in a minute; failed changes; hosts at once

## Where AI programs work {#ai-where}

**AI session handling**, in **Settings**, **AI access**, asks **Where should AI agents work?** Your choice decides what you see when an AI program runs a command or a snippet. It doesn't change what the program may do: every check is made first, wherever the command is shown, and the limits count the same.

- **Background**: no tab opens. The command is in [the record](#ai-record).
- **Dedicated terminal** (the default): what the command prints appears, as it arrives, in a tab named after the host and the program, such as **web-01 · Claude Code**.
- **Ask me**: a question asks where the command should work, in a tab or in the background. When the command is asked about anyway, it is the same question. The answer can be kept for that program on that host, and removed again later under **AI terminal options**, **Remembered answers**, on the same page. A kept answer counts only while **Ask me** is chosen. It goes when the program is disconnected or the host is deleted.

Your organisation can take ways away, for example so that every command is shown.

#### A view is not a terminal

The tab that shows an AI program's commands is a view. It shows; it isn't a shell.

- Nothing can be typed in it, and it has no prompt.
- Each command runs once, by itself, and the AI program gets the same answer as when nothing is shown: the output, the error output and the exit code. Nothing carries over from one command to the next.
- It shows the text and colours the server sent. A title or the like that a command starts and never ends stops at the end of its line, and text marked as hidden is shown, so neither hides what the command prints. Shellglow's own lines, which say what program runs what and how it ended, are dimmer and set apart. A command can print text that looks like them: what really ran, and how it ended, is in [the record](#ai-record).
- What you see is what the server sent. In the AI program's copy, anything that looks like a secret is replaced, as always.
- It can't be shared or taken over. An AI program doesn't find it among the open sessions.
- A command that should be shown and can't be isn't run.

With **Use the same AI terminal again** on, a program keeps one view for each host; it can have eight at most. For a ninth host, the view that has been quiet longest closes to make room. With **Keep AI views open afterwards** off, a view closes five minutes after its last command ended.

#### A terminal of the program's own

When an AI program opens a session, it gets a real terminal in a tab of its own, whatever is chosen above. It types there, and you can watch it and [take it over](#ai-step-in). A program can have eight at most. With **Use the same AI terminal again** on, it gets the one it already has on that host. If session logs are on, such a terminal is recorded like any other: see [Session logs](#logs).

Under **Ask me**, the question about a new session also offers the terminals you have open on that host that can be [shared](#ai-share). Each is offered as **Share my terminal “…” with it**: choosing one shares it. The program reads what that terminal shows, and only it types there until you take over. Two terminals that go by the same name also say which tab they are in. A terminal chosen this way is never kept as an answer.

A new tab for an AI program opens beside yours and the keyboard stays where it is, unless **Switch to a new AI terminal when it opens** is on.

@index: where AI programs work; Background; Dedicated terminal; Ask me; view; AI terminal; watch an AI program; Keep AI views open afterwards; Use the same AI terminal again

## Who a terminal listens to {#ai-share}

A terminal listens to one side at a time: you, or one AI program. When a program holds a terminal, its tab says which.

While a program holds a terminal, what you type, paste or send there isn't sent, and isn't kept to be sent later. That goes for snippets, macros, scripts and typing into several panes too. Shellglow tells you, and offers **Take over**. You can still scroll, select, copy and search. What a host types by itself when it connects (**Run when connected** and **Macro when connected**) is typed all the same, and the program waits until that is done.

An AI program types only into a terminal it holds: one it opened, or one you shared with it. It can't type into or close a terminal another program holds. It closes without a question only a terminal it opened itself; closing one of yours is always asked about, also one you shared with it.

#### Sharing a terminal

To let an AI program type into a terminal you opened, choose **Share with AI agent…** in the tab's menu, and confirm. Shellglow asks each time. What the program had still asked to type there is dropped: it sends it again.

A program can also ask. When it wants to type into a terminal of yours, the question says that a yes shares the terminal with it, and shows what it wants to type. Its yes is **Share and type**. This is asked whatever your rules allow, and **Always allow** isn't offered.

Sharing gives the program that one terminal. What it types there is still checked against your rules, line by line, and your rules must let that program type on that host.

A terminal can't be shared:

- while it asks for a password;
- while a full-screen program, such as an editor, is open in it;
- while something you typed hasn't been sent;
- while it isn't connected, or only shows;
- while **Type into all panes** is on, in any tab;
- while another AI program holds it;
- when **Let me share my terminals with AI programs** is off in **Settings**, **AI access**.

Nothing is typed into the terminal to find this out. After you took a terminal back, the program can't ask for it again: share it anew from the tab's menu.

@index: share a terminal; Share with AI agent; who a terminal listens to; AI program holds a terminal; typing isn't sent; Let me share my terminals with AI programs

## Pause, take over and stop {#ai-step-in}

You can step in at any time:

- **Pause**: one program, everywhere. It changes nothing until you press **Resume**. It can still look. A program is known by its key: one that connects without it counts as a program set up by hand, isn't paused with the first, and gets only the rules made for **Every AI program**.
- **Resume**: lets a paused program go on. Its next change is judged like any other. A **Resume** button that has only just appeared, where **Pause** was a moment ago or in a list that just changed, doesn't act on the first press: Shellglow says so, and you press it again. See [Limits and pausing](#ai-limits).
- **Take over**: one terminal. It listens to you again at once. The program's calls about that terminal are cancelled, with any question about them. The program gets the terminal again only when you share it anew.
- **Stop**: one program on one host. Its calls on that host are cancelled, the terminals it holds there are yours again, and the program is paused. In a terminal on this computer, which has no host, **Stop** stops the program everywhere.
- **Stop everything now**: every program. See [Stopping everything](#ai-kill).

Where to find them:

- At the foot of a terminal a program holds: **Pause** or **Resume**, **Take over** and **Stop**. In a narrow pane they are in the menu at the end of that line, which also raises the program's profile for a while or ends a raised one. With a little more room, the buttons are there but the profile's name and the time left are not; the three bars still show the profile.
- In the tab's menu: **Take over**.
- In the command palette, for the terminal in front.
- On the **AI access** page, in the list of what is going on: **Resume** beside a paused program, **Pause** beside a program's count of changes, **Take over** beside a terminal, **End now** beside a raised profile, and **Stop** beside a call that no tab shows.

#### What these don't do

- None of them ends or undoes what a server is already running. Shellglow closes its own connection to a command it cancels; whether the command then ends is up to the server.
- **Take over** types nothing and leaves alone what runs in the terminal. To end a program running there, end it yourself, for example with **Ctrl+C**.
- None of them changes your rules or disconnects the program.

#### What else gives terminals back

- **AI access is turned off**, by you or because it has been on for as long as your organisation allows: every terminal a program holds is yours again. Raised profiles and the yeses of the session end.
- **Let me share my terminals with AI programs** is turned off: shared terminals are yours again. A terminal a program opened stays its own.
- **A program is disconnected, or connected again with a new key**: its calls stop and its terminals are yours again at once.
- **A program hasn't been connected for a minute**: its terminals are yours again. A program that only starts its connection again in that time keeps them. A terminal you shared with a program that isn't running goes back the same way.
- **Shellglow quits**: when it opens again, every terminal is yours. A pause is kept, and so is a kept answer about where commands are shown. Raised profiles aren't.

Locking Shellglow refuses every AI call, stops the ones running and ends raised profiles. A terminal a program holds stays held: nothing is typed into it while Shellglow is locked, and the program has it again after you unlock, unless you take it over.

@index: Pause; Resume; Take over; Stop; step in; take a terminal back; stop an AI program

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

To keep secrets off the disk, the record never holds text an AI program typed into a session, only its length. What a terminal or a view shows is never written to it.

#### What you do is recorded too

What you do about an AI program is in the same record, among the entries **AI access turned on, off or stopped**: pausing a program and letting it go on, stopping it, taking a terminal back, sharing one, raising a profile and its end, and changing the profile, the limits, where programs work or whether terminals may be shared. A program paused by a limit is recorded there as well, with the reason. What Shellglow does by itself, such as taking terminals back from a program that is no longer connected or ending a raised profile whose time is over, is recorded under the name Shellglow. A program can't pass for you or for Shellglow there: one that gives itself such a name is recorded with the name in quotes.

Entries for what went ahead say which profile counted, and whether the command was shown in the program's tab or the session was opened in a terminal you shared.

@index: record; audit; AI Audit Log; audit log filter; audit.jsonl; log of AI calls

## Stopping everything {#ai-kill}

To stop AI access at once, press **Stop everything now** at the top of the **AI access** page, or choose **Stop AI access** in the tray menu (on macOS, the menu of Shellglow's icon in the menu bar).

This stops every call in progress, refuses every new one, and turns AI access off. It also ends every raised profile and gives every terminal an AI program holds back to you. Your rules and connected programs are kept. AI access stays off until you press **Turn on** again.

It works while Shellglow is locked. It doesn't end what a server is already running: see [Pause, take over and stop](#ai-step-in).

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
