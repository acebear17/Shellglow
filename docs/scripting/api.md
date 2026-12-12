<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Lua API reference

Written by `shellglow-script` from `crates/shellglow-script/src/api.txt`; don't edit it here. [Writing scripts](README.md) explains the ideas behind it.

API version 1. Every time span is in seconds, unless its name ends in `_ms`.

## Values

- `api_version` (`integer`): the API version
- `version` (`string`): the engine's version
- `script` (`ScriptInfo`): the running script
- `params` (`table<string, any>`): the parameters' values
- `interactive` (`boolean`): whether someone is there to answer questions

## `shellglow.hosts`

### `shellglow.hosts.list()`

Lists the saved hosts.

Permission: `hosts.read`.

Returns:

- `hosts` (`Host[]`, optional): every saved host
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local hosts = shellglow.hosts.list()
```

### `shellglow.hosts.find(filter?)`

Finds saved hosts by name, group, tags, protocol or state.

Permission: `hosts.read`.

Parameters:

- `filter` (`HostFilter`, optional): every field given must match

Returns:

- `hosts` (`Host[]`, optional): the hosts that match
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local web = shellglow.hosts.find({ group = "Production", tags = { "web" } })
```

### `shellglow.hosts.get(name)`

Finds one saved host.

Permission: `hosts.read`.

Parameters:

- `name` (`string`): a host's id, name or address

Returns:

- `host` (`Host`, optional): the host
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local host, err = shellglow.hosts.get("web01")
```

### `shellglow.hosts.selected()`

The hosts the person chose for this run, those named by parameters included.

Returns:

- `hosts` (`Host[]`, optional): the chosen hosts
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
for _, host in ipairs(shellglow.hosts.selected()) do print(host.name) end
```

## `shellglow.groups`

### `shellglow.groups.list()`

Lists the host groups.

Permission: `groups.read`.

Returns:

- `groups` (`Group[]`, optional): every group
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local groups = shellglow.groups.list()
```

## `shellglow.sessions`

### `shellglow.sessions.connect(host, options?)`

Opens a session of the script's own, signed in with the host's saved login. It is closed when the script ends, if not before.

Permission: `sessions.connect`.

Parameters:

- `host` (`Host|string`): a host, or its id or name
- `options` (`ConnectOptions`, optional): how to connect

Returns:

- `session` (`Session`, optional): the open session
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local session, err = shellglow.sessions.connect("web01", { timeout = 10 })
```

## `Session`

### `Session:execute(command, options?)`

Runs a command and waits for it. A command that ends with an error code is still a result: check `exit_code`.

Permission: `sessions.execute`.

Parameters:

- `command` (`string`): the command line
- `options` (`ExecuteOptions`, optional): limits

Returns:

- `result` (`CommandResult`, optional): what it printed and its exit code
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local out, err = session:execute("uptime", { timeout = 10 })
```

### `Session:status()`

Whether the session is still open.

Returns:

- `status` (`string`, optional): `open` or `closed`
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
if session:status() == "closed" then return end
```

### `Session:disconnect()`

Closes the session. A connection a terminal shares stays open for it.

Returns:

- `done` (`boolean`, optional): true
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
session:disconnect()
```

### `Session:files()`

The host's files, over the same sign-in.

Returns:

- `files` (`Files`): the host's files

```lua
local files = session:files()
```

## `Files`

### `Files:list(path)`

Lists a folder on the server.

Permission: `files.remote.read`.

Parameters:

- `path` (`string`): an absolute folder

Returns:

- `entries` (`FileEntry[]`, optional): what is in it
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local entries = files:list("/etc")
```

### `Files:stat(path)`

Details of one file or folder. The error is `not_found` when there is none.

Permission: `files.remote.read`.

Parameters:

- `path` (`string`): an absolute path

Returns:

- `entry` (`FileEntry`, optional): its details
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local entry = files:stat("/etc/hosts")
```

### `Files:read_text(path, options?)`

Reads a file as text. A file larger than allowed is refused, never cut.

Permission: `files.remote.read`.

Parameters:

- `path` (`string`): an absolute path
- `options` (`ReadOptions`, optional): limits

Returns:

- `text` (`string`, optional): the whole file
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local text, err = files:read_text("/etc/hosts")
```

### `Files:write_text(path, text, options?)`

Creates a file. An existing one is replaced only with `overwrite`.

Permission: `files.remote.write`.

Parameters:

- `path` (`string`): an absolute path
- `text` (`string`): the new content
- `options` (`WriteOptions`, optional): whether to replace

Returns:

- `done` (`boolean`, optional): true
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
files:write_text("/tmp/note", "hello", { overwrite = true })
```

### `Files:mkdir(path)`

Creates a folder.

Permission: `files.remote.write`.

Parameters:

- `path` (`string`): an absolute path

Returns:

- `done` (`boolean`, optional): true
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
files:mkdir("/tmp/reports")
```

### `Files:rename(from, to)`

Renames or moves a file. Nothing is replaced.

Permission: `files.remote.write`.

Parameters:

- `from` (`string`): an absolute path
- `to` (`string`): an absolute path

Returns:

- `done` (`boolean`, optional): true
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
files:rename("/tmp/a", "/tmp/b")
```

### `Files:checksum(path)`

SHA-256 of a file. Shellglow reads the file and works it out itself, so it needs no program on the server.

Permission: `files.remote.read`.

Parameters:

- `path` (`string`): an absolute path

Returns:

- `sha256` (`string`, optional): lowercase hex
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local sum = files:checksum("/etc/hosts")
```

### `Files:download(remote, path, options?)`

Copies a file from the server to this computer.

Permission: `transfers.download`.

Parameters:

- `remote` (`string`): an absolute path on the server
- `path` (`string`): an absolute path on this computer
- `options` (`WriteOptions`, optional): whether to replace

Returns:

- `transfer` (`Transfer`, optional): what was copied
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
files:download("/etc/hosts", shellglow.params.folder .. "/hosts")
```

### `Files:upload(path, remote, options?)`

Copies a file from this computer to the server.

Permission: `transfers.upload`.

Parameters:

- `path` (`string`): an absolute path on this computer
- `remote` (`string`): an absolute path on the server
- `options` (`WriteOptions`, optional): whether to replace

Returns:

- `transfer` (`Transfer`, optional): what was copied
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
files:upload(shellglow.params.file, "/tmp/upload")
```

## `shellglow.terminal`

### `shellglow.terminal.list()`

The open terminals the person chose for this run. Others are never shown.

Permission: `sessions.output` or `sessions.interactive`.

Returns:

- `terminals` (`TerminalInfo[]`, optional): the chosen terminals
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local terminals = shellglow.terminal.list()
```

### `shellglow.terminal.attach(id)`

Takes control of a chosen terminal. Its tab shows that a script is using it.

Permission: `sessions.output` or `sessions.interactive`.

Parameters:

- `id` (`string`): from `shellglow.terminal.list`

Returns:

- `terminal` (`Terminal`, optional): the terminal
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local t = shellglow.terminal.attach(shellglow.terminal.list()[1].id)
```

## `Terminal`

### `Terminal:send(text)`

Types text. Refused while the terminal asks for a password.

Permission: `sessions.interactive`.

Parameters:

- `text` (`string`): what to type

Returns:

- `done` (`boolean`, optional): true
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
t:send("q")
```

### `Terminal:send_line(text)`

Types text and Enter. Refused while the terminal asks for a password.

Permission: `sessions.interactive`.

Parameters:

- `text` (`string`): what to type

Returns:

- `done` (`boolean`, optional): true
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
t:send_line("show version")
```

### `Terminal:read(options?)`

Reads what the terminal shows.

Permission: `sessions.output`.

Parameters:

- `options` (`TerminalReadOptions`, optional): how much

Returns:

- `text` (`string`, optional): the last lines as plain text
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local text = t:read({ lines = 20 })
```

### `Terminal:wait_for(text, options?)`

Waits until the terminal shows some text.

Permission: `sessions.output`.

Parameters:

- `text` (`string`): the text to wait for
- `options` (`WaitOptions`, optional): how long

Returns:

- `found` (`TerminalMatch`, optional): the text and the screen
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
t:wait_for("$ ", { timeout = 10 })
```

### `Terminal:wait_for_pattern(pattern, options?)`

Waits until the terminal shows a match.

Permission: `sessions.output`.

Parameters:

- `pattern` (`string`): a regular expression
- `options` (`WaitOptions`, optional): how long

Returns:

- `found` (`TerminalMatch`, optional): what matched and the screen
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
t:wait_for_pattern("[#$] $")
```

### `Terminal:release()`

Gives the terminal back. It stays open.

Returns:

- `done` (`boolean`, optional): true
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
t:release()
```

## `shellglow.fs`

### `shellglow.fs.list(path)`

Lists an approved folder on this computer.

Permission: `files.local.read`.

Parameters:

- `path` (`string`): an absolute folder on this computer

Returns:

- `entries` (`FileEntry[]`, optional): what is in it
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local entries = shellglow.fs.list(shellglow.params.folder)
```

### `shellglow.fs.read_text(path, options?)`

Reads a file in an approved folder.

Permission: `files.local.read`.

Parameters:

- `path` (`string`): an absolute path
- `options` (`ReadOptions`, optional): limits

Returns:

- `text` (`string`, optional): the whole file
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local text = shellglow.fs.read_text(shellglow.params.file)
```

### `shellglow.fs.write_text(path, text, options?)`

Creates a file in an approved folder. An existing one is replaced only with `overwrite`.

Permission: `files.local.write`.

Parameters:

- `path` (`string`): an absolute path
- `text` (`string`): the new content
- `options` (`WriteOptions`, optional): whether to replace

Returns:

- `done` (`boolean`, optional): true
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
shellglow.fs.write_text(shellglow.params.folder .. "/out.txt", "hello")
```

## `shellglow.ui`

### `shellglow.ui.input(prompt, default?)`

Asks for text. Never ask for a password: scripts can't use one.

Parameters:

- `prompt` (`string`): the question
- `default` (`string`, optional): filled in already

Returns:

- `text` (`string`, optional): the answer
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local name = shellglow.ui.input("Service name", "sshd")
```

### `shellglow.ui.number(prompt, default?, options?)`

Asks for a number.

Parameters:

- `prompt` (`string`): the question
- `default` (`number`, optional): filled in already
- `options` (`NumberOptions`, optional): the range

Returns:

- `number` (`number`, optional): the answer
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local days = shellglow.ui.number("Days", 30, { min = 1 })
```

### `shellglow.ui.select(prompt, options, default?)`

Asks to choose one.

Parameters:

- `prompt` (`string`): the question
- `options` (`string[]`): what to choose from
- `default` (`string`, optional): chosen already

Returns:

- `choice` (`string`, optional): the answer
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local env = shellglow.ui.select("Environment", { "dev", "prod" })
```

### `shellglow.ui.multi_select(prompt, options, default?)`

Asks to choose any number.

Parameters:

- `prompt` (`string`): the question
- `options` (`string[]`): what to choose from
- `default` (`string[]`, optional): chosen already

Returns:

- `choices` (`string[]`, optional): the answers
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local picked = shellglow.ui.multi_select("Checks", { "cpu", "disk" })
```

### `shellglow.ui.checkbox(prompt, default?)`

Asks for yes or no with a checkbox.

Parameters:

- `prompt` (`string`): the question
- `default` (`boolean`, optional): ticked already

Returns:

- `on` (`boolean`, optional): the answer
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local all = shellglow.ui.checkbox("Include snapshots")
```

### `shellglow.ui.confirm(prompt)`

Asks to confirm.

Parameters:

- `prompt` (`string`): the question

Returns:

- `yes` (`boolean`, optional): the answer
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
if not shellglow.ui.confirm("Go on?") then return end
```

### `shellglow.ui.file(prompt)`

Asks for a file to read. Choosing it allows the script to read it, if it has files.local.read.

Parameters:

- `prompt` (`string`): the question

Returns:

- `path` (`string`, optional): the file
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local path = shellglow.ui.file("Host list")
```

### `shellglow.ui.save_file(prompt, suggested?)`

Asks where to save. Choosing it allows the script to write it, if it has files.local.write.

Parameters:

- `prompt` (`string`): the question
- `suggested` (`string`, optional): a file name

Returns:

- `path` (`string`, optional): the file
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local path = shellglow.ui.save_file("Save as", "report.txt")
```

### `shellglow.ui.directory(prompt)`

Asks for a folder. Choosing it allows the script to use it, for what it may already do.

Parameters:

- `prompt` (`string`): the question

Returns:

- `path` (`string`, optional): the folder
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local folder = shellglow.ui.directory("Output folder")
```

### `shellglow.ui.notify(message)`

Shows a notification.

Permission: `notifications.show`.

Parameters:

- `message` (`string`): what to say

Returns:

- `done` (`boolean`, optional): true
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
shellglow.ui.notify("Finished")
```

### `shellglow.ui.table(rows, options?)`

Shows rows as a table.

Parameters:

- `rows` (`table[]`): one table per row
- `options` (`ReportOptions`, optional): title and column order

Returns:

- `done` (`boolean`, optional): true
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
shellglow.ui.table({ { host = "web01", up = true } })
```

### `shellglow.ui.progress(done, total?, message?)`

Shows progress. The same as `shellglow.progress`.

Parameters:

- `done` (`number`): how much is done, or a fraction from 0 to 1 without a total
- `total` (`number`, optional): out of how much
- `message` (`string`, optional): what is happening

```lua
shellglow.ui.progress(3, 10, "Checking web03")
```

## `shellglow`

### `shellglow.progress(done, total?, message?)`

Shows progress.

Parameters:

- `done` (`number`): how much is done, or a fraction from 0 to 1 without a total
- `total` (`number`, optional): out of how much
- `message` (`string`, optional): what is happening

```lua
shellglow.progress(0.5)
```

## `shellglow.log`

### `shellglow.log.debug(message, fields?)`

Writes a debug line to the execution's output.

Parameters:

- `message` (`any`): what to say
- `fields` (`table`, optional): details, where `host` names the host it is about

```lua
shellglow.log.debug("raw", { value = 3 })
```

### `shellglow.log.info(message, fields?)`

Writes a line to the execution's output.

Parameters:

- `message` (`any`): what to say
- `fields` (`table`, optional): details, where `host` names the host it is about

```lua
shellglow.log.info("checked", { host = host.name })
```

### `shellglow.log.warn(message, fields?)`

Writes a warning to the execution's output.

Parameters:

- `message` (`any`): what to say
- `fields` (`table`, optional): details, where `host` names the host it is about

```lua
shellglow.log.warn("disk is filling up")
```

### `shellglow.log.error(message, fields?)`

Writes an error to the execution's output. The script goes on.

Parameters:

- `message` (`any`): what to say
- `fields` (`table`, optional): details, where `host` names the host it is about

```lua
shellglow.log.error(err.message)
```

## `shellglow.report`

### `shellglow.report.new(options?)`

Starts a report.

Parameters:

- `options` (`ReportOptions`, optional): title and column order

Returns:

- `report` (`Report`): an empty report

```lua
local report = shellglow.report.new({ title = "Uptime", columns = { "host", "uptime" } })
```

## `Report`

### `Report:add(row)`

Adds a row.

Parameters:

- `row` (`table<string, any>`): column name to value

Returns:

- `count` (`integer`): rows so far

```lua
report:add({ host = "web01", uptime = 12 })
```

### `Report:columns(names)`

Sets which columns are shown, and their order.

Parameters:

- `names` (`string[]`): in order

```lua
report:columns({ "host", "uptime" })
```

### `Report:rows()`

The rows so far.

Returns:

- `rows` (`table[]`): every row

```lua
local rows = report:rows()
```

### `Report:show()`

Shows the report as a table.

Returns:

- `done` (`boolean`, optional): true
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
report:show()
```

### `Report:export_csv(path?)`

Saves as CSV. Text a spreadsheet would run as a formula is made harmless.

Permission: `reports.export`.

Parameters:

- `path` (`string`, optional): an absolute path (without one a save dialog asks)

Returns:

- `path` (`string`, optional): where it was saved
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
report:export_csv()
```

### `Report:export_json(path?)`

Saves as JSON.

Permission: `reports.export`.

Parameters:

- `path` (`string`, optional): an absolute path (without one a save dialog asks)

Returns:

- `path` (`string`, optional): where it was saved
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
report:export_json()
```

### `Report:export_markdown(path?)`

Saves as a Markdown table.

Permission: `reports.export`.

Parameters:

- `path` (`string`, optional): an absolute path (without one a save dialog asks)

Returns:

- `path` (`string`, optional): where it was saved
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
report:export_markdown()
```

### `Report:export_html(path?)`

Saves as an HTML page without scripts.

Permission: `reports.export`.

Parameters:

- `path` (`string`, optional): an absolute path (without one a save dialog asks)

Returns:

- `path` (`string`, optional): where it was saved
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
report:export_html()
```

## `shellglow`

### `shellglow.parallel(items, options, fn)`

Runs a function for each item, several at a time. Items take turns while they wait for servers: no two run Lua at the same moment.

Parameters:

- `items` (`any[]`): what to work on
- `options` (`ParallelOptions|nil`): how
- `fn` (`fun(item: any): any`): called once per item

Returns:

- `results` (`any[]`): what `fn` returned, in the order of the items (a failed item is `{ ok = false, index, error }`)
- `summary` (`ParallelSummary`): the counts

```lua
local results, summary = shellglow.parallel(hosts, { concurrency = 5, timeout = 30 }, check)
```

## `shellglow.json`

### `shellglow.json.encode(value, options?)`

Turns a value into JSON.

Parameters:

- `value` (`any`): what to write
- `options` (`JsonOptions`, optional): how

Returns:

- `text` (`string`): JSON

```lua
local text = shellglow.json.encode({ a = 1 })
```

### `shellglow.json.decode(text)`

Reads JSON.

Parameters:

- `text` (`string`): JSON

Returns:

- `value` (`any`, optional): the value
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local value, err = shellglow.json.decode(out.stdout)
```

## `shellglow.csv`

### `shellglow.csv.parse(text, options?)`

Reads CSV.

Parameters:

- `text` (`string`): CSV
- `options` (`CsvOptions`, optional): how

Returns:

- `rows` (`table[]`, optional): by column name, or by number without a header
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local rows = shellglow.csv.parse(text)
```

### `shellglow.csv.encode(rows, options?)`

Writes CSV, with formulas made harmless.

Parameters:

- `rows` (`table[]`): one table per row, whose keys are the column names (a row from `csv.parse` with `header = false` has numbers for keys: name its fields first)
- `options` (`ReportOptions`, optional): column order

Returns:

- `text` (`string`): CSV

```lua
local text = shellglow.csv.encode(rows)
```

## `shellglow.time`

### `shellglow.time.now()`

The time now.

Returns:

- `seconds` (`number`): since 1970, with a fraction

```lua
local t = shellglow.time.now()
```

### `shellglow.time.unix()`

The time now, in whole seconds.

Returns:

- `seconds` (`integer`): since 1970

```lua
local t = shellglow.time.unix()
```

### `shellglow.time.format(time?, format?, options?)`

Formats a time.

Parameters:

- `time` (`number`, optional): seconds since 1970, now without it
- `format` (`string`, optional): as `strftime`, with `%Y %y %m %d %e %H %I %M %S %p %j %a %A %b %B %F %T %X %x %c %z %Z %%`. Any other conversion is an error
- `options` (`TimeOptions`, optional): in which zone

Returns:

- `text` (`string`): the formatted time

```lua
local day = shellglow.time.format(nil, "%Y-%m-%d")
```

### `shellglow.time.iso(time?)`

Formats a time for machines.

Parameters:

- `time` (`number`, optional): seconds since 1970, now without it

Returns:

- `text` (`string`): as RFC 3339, in UTC

```lua
local stamp = shellglow.time.iso()
```

### `shellglow.time.parse(text)`

Reads a date and time.

Parameters:

- `text` (`string`): RFC 3339, or `2026-01-31 12:00` in UTC

Returns:

- `seconds` (`integer`, optional): since 1970
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local t = shellglow.time.parse("2026-01-31T12:00:00Z")
```

## `shellglow.str`

### `shellglow.str.split(text, separator?)`

Splits text at a plain separator.

Parameters:

- `text` (`string`): the text
- `separator` (`string`, optional): `,` without it

Returns:

- `parts` (`string[]`): the parts

```lua
local parts = shellglow.str.split("a,b")
```

### `shellglow.str.trim(text)`

Removes space from both ends.

Parameters:

- `text` (`string`): the text

Returns:

- `trimmed` (`string`): without space around it

```lua
local name = shellglow.str.trim(" a ")
```

### `shellglow.str.ltrim(text)`

Removes space from the start.

Parameters:

- `text` (`string`): the text

Returns:

- `trimmed` (`string`): without space before it

```lua
local name = shellglow.str.ltrim(" a")
```

### `shellglow.str.rtrim(text)`

Removes space from the end.

Parameters:

- `text` (`string`): the text

Returns:

- `trimmed` (`string`): without space after it

```lua
local name = shellglow.str.rtrim("a ")
```

### `shellglow.str.starts_with(text, prefix)`

Whether text starts with a prefix.

Parameters:

- `text` (`string`): the text
- `prefix` (`string`): what to look for

Returns:

- `yes` (`boolean`): whether it does

```lua
local web = shellglow.str.starts_with(host.name, "web")
```

### `shellglow.str.ends_with(text, suffix)`

Whether text ends with a suffix.

Parameters:

- `text` (`string`): the text
- `suffix` (`string`): what to look for

Returns:

- `yes` (`boolean`): whether it does

```lua
local lua = shellglow.str.ends_with("a.lua", ".lua")
```

### `shellglow.str.contains(text, part)`

Whether text holds a part, as plain text.

Parameters:

- `text` (`string`): the text
- `part` (`string`): what to look for

Returns:

- `yes` (`boolean`): whether it does

```lua
local dotted = shellglow.str.contains("a.b", ".")
```

### `shellglow.str.lines(text)`

Splits text into lines.

Parameters:

- `text` (`string`): the text

Returns:

- `lines` (`string[]`): without line ends

```lua
for _, line in ipairs(shellglow.str.lines(out.stdout)) do print(line) end
```

### `shellglow.str.pad(text, width, right?)`

Fills text with spaces to a width.

Parameters:

- `text` (`string`): the text
- `width` (`integer`): in characters
- `right` (`boolean`, optional): fill after the text (true)

Returns:

- `padded` (`string`): the filled text

```lua
local cell = shellglow.str.pad("a", 10)
```

## `shellglow.re`

### `shellglow.re.is_match(pattern, text)`

Whether a regular expression matches. Runs in linear time.

Parameters:

- `pattern` (`string`): a regular expression
- `text` (`string`): the text

Returns:

- `yes` (`boolean`): whether it matches

```lua
local web = shellglow.re.is_match("^web\\d+$", host.name)
```

### `shellglow.re.find(pattern, text)`

The first match and where it is.

Parameters:

- `pattern` (`string`): a regular expression
- `text` (`string`): the text

Returns:

- `match` (`RegexMatch`, optional): nil without a match

```lua
local m = shellglow.re.find("\\d+", "web01")
```

### `shellglow.re.find_all(pattern, text, limit?)`

Every match.

Parameters:

- `pattern` (`string`): a regular expression
- `text` (`string`): the text
- `limit` (`integer`, optional): at most this many

Returns:

- `matches` (`string[]`): the text of each match

```lua
local numbers = shellglow.re.find_all("\\d+", "1 2 3")
```

### `shellglow.re.captures(pattern, text)`

The groups of the first match.

Parameters:

- `pattern` (`string`): a regular expression
- `text` (`string`): the text

Returns:

- `groups` (`table`, optional): by number and by name, with all of it in `match` (nil without a match)

```lua
local c = shellglow.re.captures("(?<major>\\d+)\\.(\\d+)", "5.4")
```

### `shellglow.re.replace(pattern, text, with, limit?)`

Replaces matches.

Parameters:

- `pattern` (`string`): a regular expression
- `text` (`string`): the text
- `with` (`string`): the new text, where `$1` and `$name` are groups
- `limit` (`integer`, optional): at most this many

Returns:

- `replaced` (`string`): the new text

```lua
local one = shellglow.re.replace("\\s+", "a  b", " ")
```

### `shellglow.re.split(pattern, text)`

Splits text at each match.

Parameters:

- `pattern` (`string`): a regular expression
- `text` (`string`): the text

Returns:

- `parts` (`string[]`): the parts

```lua
local words = shellglow.re.split("\\s+", line)
```

## `shellglow.base64`

### `shellglow.base64.encode(data)`

Writes Base64.

Parameters:

- `data` (`string`): any bytes

Returns:

- `text` (`string`): Base64

```lua
local text = shellglow.base64.encode("hi")
```

### `shellglow.base64.decode(text)`

Reads Base64.

Parameters:

- `text` (`string`): Base64

Returns:

- `data` (`string`, optional): the bytes
- `err` (`ScriptError`, optional): why it failed, when the first value is nil

```lua
local data = shellglow.base64.decode("aGk=")
```

## `shellglow`

### `shellglow.uuid()`

A new random UUID.

Returns:

- `id` (`string`): version 4

```lua
local id = shellglow.uuid()
```

## `shellglow.hash`

### `shellglow.hash.sha256(data)`

SHA-256.

Parameters:

- `data` (`string`): any bytes

Returns:

- `hex` (`string`): lowercase hex

```lua
local sum = shellglow.hash.sha256(text)
```

### `shellglow.hash.sha512(data)`

SHA-512.

Parameters:

- `data` (`string`): any bytes

Returns:

- `hex` (`string`): lowercase hex

```lua
local sum = shellglow.hash.sha512(text)
```

## `shellglow`

### `shellglow.sleep(seconds)`

Waits. Cancelling ends it at once.

Parameters:

- `seconds` (`number`): at most 60 at once

```lua
shellglow.sleep(1)
```

### `shellglow.timer()`

Starts a timer.

Returns:

- `timer` (`Timer`): running

```lua
local t = shellglow.timer()
```

## `Timer`

### `Timer:elapsed()`

Seconds since the timer started.

Returns:

- `seconds` (`number`): with a fraction

```lua
print(t:elapsed())
```

### `Timer:elapsed_ms()`

Milliseconds since the timer started.

Returns:

- `milliseconds` (`integer`): in whole numbers

```lua
print(t:elapsed_ms())
```

## `shellglow`

### `shellglow.error(code, message?)`

Raises an error with a code. It never returns.

Parameters:

- `code` (`string`): a stable code
- `message` (`string`, optional): for people

```lua
shellglow.error("not_ready", "the service isn't up")
```

## `shellglow.errors`

### `shellglow.errors.of(caught)`

Any caught error as a code and a message.

Parameters:

- `caught` (`any`): what `pcall` gave

Returns:

- `error` (`ScriptError`): its code and message

```lua
local ok, e = pcall(check); if not ok then print(shellglow.errors.of(e).code) end
```

## Types

### `ScriptError`

Why something failed.

Fields:

- `code` (`string`): stable, see the error codes
- `message` (`string`): for people

### `Host`

A saved host. Never a login.

Fields:

- `id` (`string`): stable
- `name` (`string`): as saved
- `address` (`string`): name or IP
- `protocol` (`string`): `ssh`, `telnet` and so on
- `groups` (`string[]`): group names from the top down
- `group_ids` (`string[]`): their ids
- `tags` (`string[]`): its tags
- `os` (`string`): as detected
- `favorite` (`boolean`): marked as one
- `connected` (`boolean`): a terminal to it is open

### `HostFilter`

What `shellglow.hosts.find` looks for.

Fields:

- `name` (`string`, optional): part of the name or address
- `group` (`string`, optional): a group's name or id, groups inside it included
- `tags` (`string[]`, optional): all of them
- `protocol` (`string`, optional): `ssh` and so on
- `state` (`string`, optional): `connected` or `disconnected`
- `favorite` (`boolean`, optional): only these
- `selected` (`boolean`, optional): only hosts chosen for this run

### `Group`

A host group.

Fields:

- `id` (`string`): stable
- `name` (`string`): as saved
- `path` (`string`): with its parents
- `parent` (`string`, optional): the parent's id

### `ConnectOptions`

How to connect.

Fields:

- `timeout` (`number`, optional): seconds (30)
- `reuse` (`boolean`, optional): use a connection that is open already (false)

### `ExecuteOptions`

Limits of a command.

Fields:

- `timeout` (`number`, optional): seconds (60)

### `Session`

A session the script opened.

Fields:

- `id` (`integer`): its number in this run
- `host` (`Host`): where it goes

### `CommandResult`

What a command did.

Fields:

- `stdout` (`string`): what it printed
- `stderr` (`string`): its errors
- `exit_code` (`integer`, optional): 0 is success
- `duration_ms` (`integer`): how long it took
- `truncated` (`boolean`): it printed more than is kept

### `Files`

Files on a host.

### `FileEntry`

A file or folder.

Fields:

- `name` (`string`): without the folder
- `path` (`string`): absolute
- `kind` (`string`): `file`, `folder` or `link`
- `size` (`integer`): bytes
- `modified` (`integer`, optional): seconds since 1970
- `mode` (`integer`, optional): Unix permissions

### `ReadOptions`

Limits of a read.

Fields:

- `max` (`integer`, optional): bytes (a larger file is refused)

### `WriteOptions`

How to write.

Fields:

- `overwrite` (`boolean`, optional): replace an existing file (false)

### `Transfer`

What was copied.

Fields:

- `bytes` (`integer`): its size
- `sha256` (`string`): of the content

### `TerminalInfo`

An open terminal chosen for this run.

Fields:

- `id` (`string`): for `shellglow.terminal.attach`
- `title` (`string`): of its tab
- `host` (`string`, optional): its host's id
- `protocol` (`string`): `ssh` and so on

### `Terminal`

A terminal the script controls.

Fields:

- `id` (`string`): as in the list

### `TerminalReadOptions`

How much to read.

Fields:

- `lines` (`integer`, optional): the last lines (50)

### `WaitOptions`

How long to wait.

Fields:

- `timeout` (`number`, optional): seconds (30)

### `TerminalMatch`

What a wait found.

Fields:

- `text` (`string`): what matched
- `screen` (`string`): what the terminal showed

### `NumberOptions`

The range of a number.

Fields:

- `min` (`number`, optional): the least
- `max` (`number`, optional): the most

### `ReportOptions`

How a report looks.

Fields:

- `title` (`string`, optional): shown above it
- `columns` (`string[]`, optional): in order

### `Report`

Rows with named columns.

Fields:

- `title` (`string`): shown above it
- `count` (`integer`): rows so far

### `ParallelOptions`

How `shellglow.parallel` works.

Fields:

- `concurrency` (`integer`, optional): at once (5, up to the limit)
- `timeout` (`number`, optional): seconds per item
- `overall_timeout` (`number`, optional): seconds for all
- `stop_on_error` (`boolean`, optional): stop at the first error
- `sequential` (`boolean`, optional): one after another

### `ParallelSummary`

How the items ended.

Fields:

- `total` (`integer`): all of them
- `completed` (`integer`): returned
- `failed` (`integer`): raised an error
- `timed_out` (`integer`): took too long
- `cancelled` (`integer`): didn't get to the end
- `overall_timed_out` (`boolean`): all of it took too long

### `JsonOptions`

How JSON is written.

Fields:

- `pretty` (`boolean`, optional): with line breaks (false)

### `CsvOptions`

How CSV is read.

Fields:

- `header` (`boolean`, optional): the first row names the columns (true)
- `separator` (`string`, optional): one character (a comma)

### `TimeOptions`

How a time is shown.

Fields:

- `utc` (`boolean`, optional): in UTC, not local time (false)

### `RegexMatch`

A match.

Fields:

- `start` (`integer`): first byte, from 1
- `stop` (`integer`): last byte
- `text` (`string`): what matched

### `Timer`

A running timer.

### `ScriptInfo`

The running script.

Fields:

- `id` (`string`): in the library
- `name` (`string`): its name
- `version` (`string`): its version
- `execution_id` (`string`): this run

## Permissions

| Name | Authority | Lets a script |
|---|---|---|
| `hosts.read` | Low | See saved hosts: names, addresses, protocols, groups and tags (never passwords or keys) |
| `groups.read` | Low | See host groups |
| `sessions.connect` | Medium | Open its own connections to the approved hosts |
| `sessions.execute` | High | Run any command on the approved hosts, with your account there |
| `sessions.interactive` | High | Type into the terminal sessions you selected |
| `sessions.output` | Medium | Read what the terminal sessions you selected show |
| `files.remote.read` | Medium | Read files on the approved hosts |
| `files.remote.write` | High | Create, change and rename files on the approved hosts |
| `files.local.read` | Medium | Read files in the approved folders on this computer |
| `files.local.write` | High | Create and change files in the approved folders on this computer |
| `transfers.upload` | High | Send files from the approved folders to the approved hosts |
| `transfers.download` | Medium | Fetch files from the approved hosts into the approved folders |
| `reports.export` | Medium | Save reports to a file |
| `notifications.show` | Low | Show notifications |
| `schedules.create` | High | Nothing yet: kept for a later version, when a script may ask to run on a schedule |

## Error codes

`permission.denied`, `policy.denied`, `limit.memory`, `limit.instructions`, `limit.output`, `limit.targets`, `limit.nesting`, `limit.files`, `limit.calls`, `too_large`, `cancelled`, `timed_out`, `timeout`, `not_found`, `invalid_argument`, `connection.failed`, `command.failed`, `file.exists`, `file.failed`, `interaction.unavailable`, `interaction.cancelled`, `vault.locked`, `terminal.secret_input`, `unsupported`, `syntax`, `runtime`, `script.invalid`, `script.signature`, `approval.required`, `internal`
