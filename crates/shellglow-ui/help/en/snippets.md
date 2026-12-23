# Snippets and macros {#snippets}

A snippet is a script you use often, saved once so you never have to type it again. A macro is a recording of what you typed in a terminal, which Shellglow can type again for you. Both live on the **Snippets** page, which you open from the bar on the left.

The list shows your snippets, sorted by package and then by name, with the first line of each script underneath. Macros appear below them, under **Macros**. Type in **Search** at the top to narrow the list: it looks at names, packages and the text of the scripts.

Each snippet has three buttons on its right:

- **Run in this terminal** types it into the terminal you are using.
- **Run on chosen hosts** runs it on the hosts ticked under **Run on**.
- **Remove** deletes it. A message offers to undo this for a few moments.

Your organisation can turn snippets or macros off. If it has, running them is refused with a message saying so. See [Rules from your organisation](#policies).

@index: snippets; scripts; saved commands; macros; Snippets page; search snippets

## Writing a snippet {#snippets-write}

Press **New snippet** at the top of the **Snippets** page. A box opens with three fields:

- **Name**: what the snippet is called in the list. If you leave it empty, Shellglow uses the start of the script's first line.
- **Package**: an optional group, such as Web servers or Backups. Snippets in the same package sit together, and the list shows them as package / name.
- **Script**: the commands themselves, one per line, exactly as you would type them.

Press **Save** (or Enter in the name field) to keep it. A snippet with an empty script isn't saved.

To change a snippet later, click its name in the list. The same box opens, now called **Edit snippet**.

A script can hold variables that you fill in each time it runs, such as the name of a service or a folder, and a few that Shellglow fills in by itself, such as the server's address. See [Variables](#snippets-blanks).

@index: new snippet; edit snippet; package; script; snippet name

## Variables {#snippets-blanks}

A variable is a word between double curly brackets, such as {{service}}. Each time the snippet runs, Shellglow asks for it in a small box, one variable at a time, and puts your answer in its place.

For example, the script

sudo systemctl restart {{service}}

asks for **service**; type nginx and the command that runs is sudo systemctl restart nginx.

A few more things variables can do:

- **A suggested answer.** Write {{folder:/tmp}} and the box starts with /tmp already filled in. You can keep it or type something else.
- **The same variable twice.** If {{file}} appears in several places, you are asked once and every place gets the same answer.
- **Text that only looks like a variable.** Curly brackets that don't hold a plain name, such as {{.Names}} used by some programs, are left exactly as they are. To keep a real {{ in the script, write a backslash before it.

What you type is put in exactly as typed, so an answer can be several flags or a path with a wildcard; put quotes in the script around a variable whose answer should stay one word. An AI program never fills these in.

If you close the box without answering, the snippet doesn't run.

@index: blanks; variables; placeholders; curly brackets; default value

### Variables Shellglow fills in {#snippets-built-in}

These five are never asked for. Shellglow fills them in from the server the snippet runs on:

- {{host}}: the host's name, as saved in Shellglow.
- {{address}}: the server's address, as Shellglow connected to it.
- {{user}}: the user name signed in.
- {{hostname}}: the server's own host name, which can differ from the saved name.
- {{uptime}}: how long the server has been up, such as up 3 days, 4 hours.

For example, echo {{user}} on {{host}}, up for {{uptime}} runs on each server with its own values.

Shellglow doesn't paste the values into your script. It starts the line with the ones the script uses, such as SG_HOST=web-1; and puts the variable where you wrote {{host}} (and likewise SG_ADDRESS, SG_USER, SG_HOSTNAME and SG_UPTIME), written to fit the quotes around it: "$SG_HOST" outside quotes, ${SG_HOST} inside double quotes or a here-document, and '"$SG_HOST"' inside single quotes, which closes them, reads the variable and opens them again. So the value is passed as it is and never runs as a command in your script. The first three Shellglow already knows. The last two only the server knows: Shellglow asks the server's shell for them, with a small command such as $(hostname), when the snippet runs. When Shellglow doesn't know the user, the server's shell is asked for it in the same way. When it doesn't know the address, the server's shell gives the address it reaches other networks from (ip route, on Linux), else its first address (hostname -I, also only on Linux), or its host name where there is none.

Shellglow only puts in a saved name, address or user made of letters and digits without accents and the marks . _ : @ - (not starting with -), and % only in an IPv6 address such as fe80::1%eth0. Anything else is refused, wherever the variable is in the script, because a program the script hands it to (eval, ssh, sh -c, awk, sudo bash <<EOF and many more) may read it again as code. The message says so: rename the host, or type the value into the snippet instead. For example, with a host saved as web 1, echo {{host}} is refused, and with web-1 it runs. What the server reads itself ({{hostname}}, {{uptime}}, and an address or user Shellglow doesn't know) is allowed anywhere. A here-document whose end word is quoted (<<'EOF') fills nothing in, so a variable there is refused too, and so is one after a case inside $(…) or a subshell, or after quotes or a command inside $((…)), where Shellglow can't tell the quotes apart.

These variables need a POSIX shell on the server: sh, bash or zsh, as on almost every Linux or Unix server. fish, csh and PowerShell don't understand them, and on a server Shellglow knows runs Windows the snippet is refused with a message. Shellglow learns a server's system the first time it connects, and recognises Windows by the way its command prompt or PowerShell answers. They are plain shell variables, not exported, so a shell your script starts (sudo sh -c, bash script.sh) doesn't see them; text you hand it in the command line, such as sudo sh -c 'echo {{host}}', does get the value.

When an AI program runs a snippet, these five are filled in the same way, with one difference: the line is written before you are asked and before any connection, so {{address}} is the saved address and {{user}} is read on the server, as the user Shellglow signs in as. Because the line then sets variables, Shellglow asks you before it runs, unless you allowed it otherwise. A snippet that asks for other variables can only be run by you: an AI program that tries is told so, and nothing runs.

In the snippet editor, under **Script**, each of the five is listed with what it holds: press one to add it to the end of the script.

@index: built-in variables; host; address; user; hostname; uptime; server name; server address

## Running a snippet in a terminal {#snippets-here}

To use a snippet in the terminal in front of you:

1. Click in the terminal tab you want to use, so it is the active one.
2. Open the **Snippets** page.
3. Press **Run in this terminal** beside the snippet.
4. Answer any variables it asks for.

Shellglow switches back to the terminal and types the script there, followed by Enter, just as if you had typed it yourself. A script of several lines is typed line by line.

If no terminal is open, you see **Choose something first**. Open a session first: see [Terminal](#terminal).

Because the script is typed into the session, it runs with whatever the terminal is doing at that moment. Make sure the terminal is at a prompt and not in the middle of another program.

@index: run in this terminal; insert snippet; type snippet; active terminal

## Running a snippet when a host connects {#snippets-start}

Choose the snippet in the host's settings, under **Terminal**, **Run when connected**. Shellglow types it once the server is ready, each time the host connects, also when it connects again after the line dropped.

It is filled in as when you run it yourself. Nobody is there to answer, though: a variable with a suggested answer, such as {{folder:/tmp}}, gets that answer, and a snippet with one that has none doesn't run. The host's settings say so when you choose it, and a message names what it asks for when the host connects.

Shellglow also tells you when the snippet was removed since, or when your organisation turned snippets off. The host connects all the same.

@index: run when connected; startup snippet; start command; login script

## Running a snippet on several hosts {#snippets-hosts}

You can run one snippet on many servers at once, look the run over before it starts, and follow what each server does.

#### Choosing the hosts

The **Run on** panel on the right of the **Snippets** page lists your saved SSH hosts: favourites first, then by name, with numbers counted (web-2 before web-10). Tick the hosts you want.

- **Search hosts** narrows the list by name, address, group or tag. It only changes what you see: hosts you ticked stay ticked, and the line under the search says how many are chosen.
- **Select all** ticks every host. While you search, it becomes **Select all matching** or **Deselect all matching** and changes only the hosts on show.
- **Clear selection** unticks every host, shown or not.

With the keyboard: Tab reaches the list, the arrows, Home, End, Page Up and Page Down move in it, Space or Enter ticks a host, and Ctrl+A ticks all that are shown.

#### Looking the run over

Press **Run on chosen hosts** beside the snippet and answer any variables it asks for. Shellglow then shows what is about to happen: the snippet's name, how many hosts and which ones, their groups, the script, and your answers (an answer whose variable is named like a password or token is hidden). It also says which chosen hosts are left out and why, which didn't answer when last checked, and warns when the script has commands that can delete or overwrite things. Nothing runs until you press **Run on … hosts**. What you search or tick afterwards doesn't change a run you have looked over. Press **Cancel** or Escape to leave without running.

#### Following the run

The panel on the right shows how many hosts have finished, succeeded, failed, were stopped, are running or are waiting, and how long it has taken. Ten hosts run at once; the others wait their turn. Each host shows its state in words, such as **Connecting**, **Succeeded**, **Failed, exit code 3**, **Timed out** or **Result unknown**, and picking one shows what it printed. **Only what failed** hides the rest. One run goes at a time.

The script runs on its own, without a terminal window, so it can't answer questions such as a password prompt from sudo. A host whose script takes longer than two minutes is reported as timed out. A host that was removed, or whose address or sign-in changed after you looked the run over, is left out.

#### Stopping

**Stop** ends the whole run: waiting hosts never start, and Shellglow asks each running one to end its script. **Stop this host** does the same for the picked host only. Stopping can't undo what a server has already done. When a server doesn't say that the script ended, the host is shown as **Stopped here, may still run there**: check on it before running the script again. Terminals you have open on those hosts are not touched.

#### When it is over

**Retry failed** and **Retry this host** open the same review for only the hosts that failed, and warn you where the script had already started. **Copy results** puts each host's state and output on the clipboard, without the script or your answers. **Close results** goes back to the hosts; **Show the run** brings the results back.

Hosts that need a password ask for it as they would when you connect. See [Hosts](#hosts).

@index: run on chosen hosts; several servers; many hosts; Run on; results per host; stop a run; retry failed hosts; select all hosts

## Recording and playing macros {#snippets-macros}

A macro remembers what you typed in a terminal so Shellglow can type it again later.

#### Recording

1. In a terminal, press the **Record a macro** button in the bar above the terminal. It stays highlighted while recording.
2. Type your commands as usual.
3. Press **Record a macro** again to stop. A message says **Macro saved as** followed by its name.

The name is the first command you typed (shortened if it's long). Each line up to Enter becomes one step, and pauses of more than a second are kept as waits (at most 30 seconds each). After a key that can end a program, such as **Ctrl+C**, a shorter pause is kept too. Letters you deleted with Backspace are left out.

Passwords are never recorded: anything typed while the terminal hides your typing, or that didn't appear on the screen, is dropped.

#### Playing

Macros are listed on the **Snippets** page under **Macros**. Open the terminal you want to use, then press **Play** next to the macro. Shellglow switches to the terminal and types the steps there. Closing the tab stops it.

#### Changing

Click a macro to rename it or change its steps. Nothing is played while you edit it.

- **Type** types text. Keys are written as `<Enter>`, `<Tab>`, `<Esc>`, `<Up>` or `<Ctrl+C>`; end a command with `<Enter>`. To type such a word itself, write its `<` as `<lt>`.
- **Wait** pauses for a number of seconds.
- **Wait for text** pauses until the text appears in the terminal. If it doesn't appear in time, the macro stops there.
- **Play a macro** plays another macro, then goes on.

`${HOST}`, `${USER}` and `${DATE}` stand for the host's address, its user and today's date. Write `$${HOST}` to type `${HOST}` itself.

The arrows change the order of the steps. Don't write passwords in a macro: they would be saved and typed as they are. If you start a macro with `--run-macro`, use its new name after renaming it.

Your organisation can turn macros off. You can still rename, change and remove them, but not record or play them.

Press **Remove** to delete a macro; a message offers to undo it.

@index: macros; record a macro; play macro; edit a macro; rename a macro; recording keystrokes; replay typing
