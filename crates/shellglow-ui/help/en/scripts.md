# Scripts {#scripts}

A script is a small program, written in Lua, that Shellglow runs for you. It can look at your hosts, connect to the ones you choose, run commands there, read and copy files, and put what it found in a table. Lua comes with Shellglow: there is nothing to install. Scripts live on the **Scripts** page, which you open from the bar on the left.

Three things in Shellglow look alike, and each is for something else:

- A [snippet](#snippets) is a command, or a few, saved so that Shellglow types or runs them for you.
- A [macro](#snippets-macros) is a recording of what you typed in a terminal, typed again.
- A script decides for itself what to do next. It can compare answers, go through many hosts, ask you for values and build a report.

The list shows **Your scripts** first, then **Getting started** and **Examples**, which came with Shellglow. Under each name is what the script says about itself. Type in **Search** to narrow the list. Click a script to open it in a tab. Opening a script only shows it: nothing runs until you press **Run**.

Each script has buttons on its right:

- **Run** opens the script in its tab and runs it there.
- **Rename** gives it another name. Its file is renamed too.
- **Duplicate** makes a copy that is yours. For a script that came with Shellglow the button is called **Save as my own script**.
- **Export** saves a copy to a file.
- **Remove** deletes it, after asking.

At the top of the page, **New script** starts a script, **Import** adds one from a file, **Guide** opens this page, and **Stop all** appears while a script runs.

The [command palette](#start-palette) offers the same: **New script**, **Import a script**, **Scripting guide**, **Open the scripts folder**, and every listed script by its name.

@index: scripts; Lua; Scripts page; automation; script library; getting started scripts; examples; difference between snippets, macros and scripts

## Writing a script {#scripts-write}

Press **New script**, give it a name, and choose what to start from: **An empty script**, or **Run a command on the chosen hosts**. Press **Create**. The script opens in a tab, in the same editor as any other file: see [Editing files](#files-edit). Ctrl+S saves it.

While you type, Shellglow reads the script without running it. A mistake is underlined and listed under **Problems**, below the text. As you type shellglow. the editor suggests what comes next and says what each function is for.

The first lines of a script are comments that say what it is. The ones used most:

- -- @name: what the script is called in the list.
- -- @description: the line shown under its name.
- -- @permission: something the script needs to be allowed, such as sessions.execute to run commands. One line for each.
- -- @parameter: a value Shellglow asks for before the script runs: text, a number, yes or no, or one of a list.

The scripts under **Getting started** show each of these in a few lines, and none of them connects to anything. They can't be changed: press **Save as my own script** to get a copy you can change. Ctrl+Shift+S does the same for any script, with what is in the editor.

Each of your scripts is a plain .lua file in Shellglow's scripts folder. **Open the scripts folder**, in the command palette, shows where. A .lua file you put there yourself appears in the list as **Found in the scripts folder**, and is treated as an imported script. When a Lua file from somewhere else is open in a tab, **Add to my scripts** in the command palette imports it.

Don't write passwords in a script. A host's sign-in stays with the host: a script connects with it and never sees it.

@index: new script; write a script; Lua editor; script header; name; description; permission; parameter; Problems; scripts folder; lua file; Save as my own script; Add to my scripts

## Running a script {#scripts-run}

With the script's tab in front, press **Run script** in the bar above the text, or F5. What runs is what the editor holds at that moment, saved or not. If the script has a mistake, the line is shown and nothing runs.

Before it starts, Shellglow asks for what the script needs:

- **Its values**, when the script has parameters. A value that doesn't fit, such as a number out of range, is refused there, with the reason beside it. The next run starts from what you gave last.
- **Its hosts**, when the script works on hosts. Tick them as on the Snippets page. The script reaches only the hosts ticked for that run.

Then, if the script needs to be allowed something, Shellglow asks. See [What a script may do](#scripts-allow).

What the script writes appears under **Output**, below the text, with warnings and errors marked. The line above it says how the run stands: **Running**, how far it is when the script says so, and at the end **Done**, **Failed** or **Stopped**, with how long it took. What the script returns is shown as **Result**. A table shows its first 200 rows; **Save the table as CSV**, in the command palette, saves all of it.

When a run fails, the output says what kind of failure it was: a mistake in the script, a value that isn't right, something it wasn't allowed to do, something turned off here, a limit it reached, or that it was stopped. Where the script itself went wrong, its line is marked.

#### Stopping

Press **Stop script**, or Shift+F5. The script ends where it is. Stopping can't undo what a server has already done. Closing the tab of a running script asks first and then stops it, and so does closing Shellglow. **Stop all** on the Scripts page stops every script.

A script runs once at a time. Several scripts can run together, eight at most; the others wait their turn. A script stops by itself when it runs longer, uses more memory or writes more than the settings allow: see [Scripts settings](#settings-scripting).

When Shellglow is locked, what a script asks is closed without an answer, and no script starts until you unlock it.

@index: run a script; Run script; F5; stop a script; Shift+F5; Stop all; script output; Output; result; script failed; parameters; choose hosts for a script; save the table; CSV

## What a script may do {#scripts-allow}

A script that only works things out needs no permission. One that connects to hosts, runs commands, or reads and writes files says so in its first lines, and Shellglow asks you before anything of it runs. The question is called **Let … run?** and lists each thing the script asks to do, the hosts, and the folders on this computer. What deserves a second look, such as running commands, stands out.

- **Allow once** lets this run do what is listed.
- **Always allow this version** does the same and doesn't ask again while the script stays exactly as it is. Change one letter and it asks again.
- **Don't allow** runs nothing.

Shellglow holds the script to what you allowed. When a running script reaches for a host or a folder that wasn't part of it, Shellglow stops there and asks: **Allow for this run**, **Allow this once**, or **Don't allow**.

A script can also ask you something while it runs: a value, a choice, a file. That question is drawn by Shellglow and its title names the script. Don't type passwords there: the script reads what you answer.

Whatever you allow, a script never sees passwords, keys or anything else in the vault. It can't start programs on this computer, can't reach Shellglow's own folders, and reaches the network only through your hosts.

A script you imported, or one found in the scripts folder, is asked about in the same way, and only ever runs in a process of its own that the system keeps away from the rest of this computer. Where Shellglow has that process, your own scripts run in it too. On a system where Shellglow has no such process, an imported script doesn't run, and says so.

@index: script permissions; allow a script; Allow once; Always allow this version; Don't allow; what scripts can do; script questions; script safety; imported script; passwords and scripts

## Importing and exporting {#scripts-share}

Press **Import** and choose a .lua file. Shellglow copies it into your scripts, marks it **Imported**, and opens it for you to read. Nothing of it runs. If you already have a script with that name, Shellglow asks; **Keep both** gives the new one another name.

**Export** saves a copy of a script wherever you choose. The copy is the script's text and nothing else: no answers, no approvals, no output.

A script is text, up to 1 MiB. A file that isn't text is refused.

@index: import a script; export a script; share a script; Keep both; Imported

## Settings and your organisation {#scripts-rules}

**Settings**, **Scripts** holds how long a script may run, how much it may use, and what is kept of finished runs. See [Scripts settings](#settings-scripting).

Your organisation can turn scripts off, or parts of them: writing new ones, changing them, importing, exporting, running commands on servers, reaching files. It can also require scripts to be signed. What is turned off says so where you would use it. See [Rules from your organisation](#policies).

@index: script settings; scripts turned off; signed scripts; script limits
