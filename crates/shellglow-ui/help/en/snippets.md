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

## Running a snippet on several hosts {#snippets-hosts}

You can run one snippet on many servers at once and see what each one answered.

1. On the **Snippets** page, look at the **Run on** panel on the right. It lists your saved SSH hosts.
2. Switch on each host you want.
3. Press **Run on chosen hosts** beside the snippet, and answer any variables it asks for.

Shellglow connects to each host in the background and runs the script there. Under the list of hosts, each one shows its name with a mark:

- … while it is still running;
- ✓ when the script finished successfully;
- ✕ when it ended with an error or couldn't connect.

What each host printed appears under its name. The script runs on its own, without a terminal window, so it can't answer questions such as a password prompt from sudo. A run that takes longer than two minutes is stopped.

If no host is switched on, you see **Choose something first**. Hosts that need a password ask for it as they would when you connect. See [Hosts](#hosts).

@index: run on chosen hosts; several servers; many hosts; Run on; results per host

## Recording and playing macros {#snippets-macros}

A macro remembers what you typed in a terminal so Shellglow can type it again later.

#### Recording

1. In a terminal, press the **Record a macro** button in the bar above the terminal. It stays highlighted while recording.
2. Type your commands as usual.
3. Press **Record a macro** again to stop. A message says **Macro saved as** followed by its name.

The name is the first command you typed (shortened if it's long). Each line up to Enter becomes one step, and pauses of more than a second are kept as waits (at most 30 seconds each). Letters you deleted with Backspace are left out.

Passwords are never recorded: anything typed while the terminal hides your typing, or that didn't appear on the screen, is dropped.

#### Playing

Macros are listed on the **Snippets** page under **Macros**. Open the terminal you want to use, then click the macro or press **Play**. Shellglow switches to the terminal and types the steps there. Closing the tab stops it.

Press **Remove** to delete a macro; a message offers to undo it.

@index: macros; record a macro; play macro; recording keystrokes; replay typing
