---@meta shellglow
-- Written by shellglow-script (src/documentation.rs); don't edit it here.
-- Type information only: this file is never run.
-- Shellglow Lua API 1

---Why something failed.
---@class shellglow.ScriptError
---@field code string stable, see the error codes
---@field message string for people
local ScriptError = {}

---A saved host. Never a login.
---@class shellglow.Host
---@field id string stable
---@field name string as saved
---@field address string name or IP
---@field protocol string `ssh`, `telnet` and so on
---@field groups string[] group names from the top down
---@field group_ids string[] their ids
---@field tags string[] its tags
---@field os string as detected
---@field favorite boolean marked as one
---@field connected boolean a terminal to it is open
local Host = {}

---What `shellglow.hosts.find` looks for.
---@class shellglow.HostFilter
---@field name? string part of the name or address
---@field group? string a group's name or id, groups inside it included
---@field tags? string[] all of them
---@field protocol? string `ssh` and so on
---@field state? string `connected` or `disconnected`
---@field favorite? boolean only these
---@field selected? boolean only hosts chosen for this run
local HostFilter = {}

---A host group.
---@class shellglow.Group
---@field id string stable
---@field name string as saved
---@field path string with its parents
---@field parent? string the parent's id
local Group = {}

---How to connect.
---@class shellglow.ConnectOptions
---@field timeout? number seconds (30)
---@field reuse? boolean use a connection that is open already (false)
local ConnectOptions = {}

---Limits of a command.
---@class shellglow.ExecuteOptions
---@field timeout? number seconds (60)
local ExecuteOptions = {}

---A session the script opened.
---@class shellglow.Session
---@field id integer its number in this run
---@field host shellglow.Host where it goes
local Session = {}

---What a command did.
---@class shellglow.CommandResult
---@field stdout string what it printed
---@field stderr string its errors
---@field exit_code? integer 0 is success
---@field duration_ms integer how long it took
---@field truncated boolean it printed more than is kept
local CommandResult = {}

---Files on a host.
---@class shellglow.Files
local Files = {}

---A file or folder.
---@class shellglow.FileEntry
---@field name string without the folder
---@field path string absolute
---@field kind string `file`, `folder` or `link`
---@field size integer bytes
---@field modified? integer seconds since 1970
---@field mode? integer Unix permissions
local FileEntry = {}

---Limits of a read.
---@class shellglow.ReadOptions
---@field max? integer bytes (a larger file is refused)
local ReadOptions = {}

---How to write.
---@class shellglow.WriteOptions
---@field overwrite? boolean replace an existing file (false)
local WriteOptions = {}

---What was copied.
---@class shellglow.Transfer
---@field bytes integer its size
---@field sha256 string of the content
local Transfer = {}

---An open terminal chosen for this run.
---@class shellglow.TerminalInfo
---@field id string for `shellglow.terminal.attach`
---@field title string of its tab
---@field host? string its host's id
---@field protocol string `ssh` and so on
local TerminalInfo = {}

---A terminal the script controls.
---@class shellglow.Terminal
---@field id string as in the list
local Terminal = {}

---How much to read.
---@class shellglow.TerminalReadOptions
---@field lines? integer the last lines (50)
local TerminalReadOptions = {}

---How long to wait.
---@class shellglow.WaitOptions
---@field timeout? number seconds (30)
local WaitOptions = {}

---What a wait found.
---@class shellglow.TerminalMatch
---@field text string what matched
---@field screen string what the terminal showed
local TerminalMatch = {}

---The range of a number.
---@class shellglow.NumberOptions
---@field min? number the least
---@field max? number the most
local NumberOptions = {}

---How a report looks.
---@class shellglow.ReportOptions
---@field title? string shown above it
---@field columns? string[] in order
local ReportOptions = {}

---Rows with named columns.
---@class shellglow.Report
---@field title string shown above it
---@field count integer rows so far
local Report = {}

---How `shellglow.parallel` works.
---@class shellglow.ParallelOptions
---@field concurrency? integer at once (5, up to the limit)
---@field timeout? number seconds per item
---@field overall_timeout? number seconds for all
---@field stop_on_error? boolean stop at the first error
---@field sequential? boolean one after another
local ParallelOptions = {}

---How the items ended.
---@class shellglow.ParallelSummary
---@field total integer all of them
---@field completed integer returned
---@field failed integer raised an error
---@field timed_out integer took too long
---@field cancelled integer didn't get to the end
---@field overall_timed_out boolean all of it took too long
local ParallelSummary = {}

---How JSON is written.
---@class shellglow.JsonOptions
---@field pretty? boolean with line breaks (false)
local JsonOptions = {}

---How CSV is read.
---@class shellglow.CsvOptions
---@field header? boolean the first row names the columns (true)
---@field separator? string one character (a comma)
local CsvOptions = {}

---How a time is shown.
---@class shellglow.TimeOptions
---@field utc? boolean in UTC, not local time (false)
local TimeOptions = {}

---A match.
---@class shellglow.RegexMatch
---@field start integer first byte, from 1
---@field stop integer last byte
---@field text string what matched
local RegexMatch = {}

---A running timer.
---@class shellglow.Timer
local Timer = {}

---The running script.
---@class shellglow.ScriptInfo
---@field id string in the library
---@field name string its name
---@field version string its version
---@field execution_id string this run
local ScriptInfo = {}

---The Shellglow API.
---@class shellglow
---@field api_version integer the API version
---@field version string the engine's version
---@field script shellglow.ScriptInfo the running script
---@field params table<string, any> the parameters' values
---@field interactive boolean whether someone is there to answer questions
shellglow = {}

shellglow.hosts = {}
shellglow.groups = {}
shellglow.sessions = {}
shellglow.terminal = {}
shellglow.fs = {}
shellglow.ui = {}
shellglow.log = {}
shellglow.report = {}
shellglow.json = {}
shellglow.csv = {}
shellglow.time = {}
shellglow.str = {}
shellglow.re = {}
shellglow.base64 = {}
shellglow.hash = {}
shellglow.errors = {}

---Lists the saved hosts.
---
---Needs `hosts.read`.
---
---```lua
---local hosts = shellglow.hosts.list()
---```
---@return shellglow.Host[]? hosts # every saved host
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.hosts.list() end

---Finds saved hosts by name, group, tags, protocol or state.
---
---Needs `hosts.read`.
---
---```lua
---local web = shellglow.hosts.find({ group = "Production", tags = { "web" } })
---```
---@param filter? shellglow.HostFilter every field given must match
---@return shellglow.Host[]? hosts # the hosts that match
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.hosts.find(filter) end

---Finds one saved host.
---
---Needs `hosts.read`.
---
---```lua
---local host, err = shellglow.hosts.get("web01")
---```
---@param name string a host's id, name or address
---@return shellglow.Host? host # the host
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.hosts.get(name) end

---The hosts the person chose for this run, those named by parameters included.
---
---```lua
---for _, host in ipairs(shellglow.hosts.selected()) do print(host.name) end
---```
---@return shellglow.Host[]? hosts # the chosen hosts
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.hosts.selected() end

---Lists the host groups.
---
---Needs `groups.read`.
---
---```lua
---local groups = shellglow.groups.list()
---```
---@return shellglow.Group[]? groups # every group
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.groups.list() end

---Opens a session of the script's own, signed in with the host's saved login. It is closed when the script ends, if not before.
---
---Needs `sessions.connect`.
---
---```lua
---local session, err = shellglow.sessions.connect("web01", { timeout = 10 })
---```
---@param host shellglow.Host|string a host, or its id or name
---@param options? shellglow.ConnectOptions how to connect
---@return shellglow.Session? session # the open session
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.sessions.connect(host, options) end

---Runs a command and waits for it. A command that ends with an error code is still a result: check `exit_code`.
---
---Needs `sessions.execute`.
---
---```lua
---local out, err = session:execute("uptime", { timeout = 10 })
---```
---@param command string the command line
---@param options? shellglow.ExecuteOptions limits
---@return shellglow.CommandResult? result # what it printed and its exit code
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Session:execute(command, options) end

---Whether the session is still open.
---
---```lua
---if session:status() == "closed" then return end
---```
---@return string? status # `open` or `closed`
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Session:status() end

---Closes the session. A connection a terminal shares stays open for it.
---
---```lua
---session:disconnect()
---```
---@return boolean? done # true
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Session:disconnect() end

---The host's files, over the same sign-in.
---
---```lua
---local files = session:files()
---```
---@return shellglow.Files files # the host's files
function Session:files() end

---Lists a folder on the server.
---
---Needs `files.remote.read`.
---
---```lua
---local entries = files:list("/etc")
---```
---@param path string an absolute folder
---@return shellglow.FileEntry[]? entries # what is in it
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Files:list(path) end

---Details of one file or folder. The error is `not_found` when there is none.
---
---Needs `files.remote.read`.
---
---```lua
---local entry = files:stat("/etc/hosts")
---```
---@param path string an absolute path
---@return shellglow.FileEntry? entry # its details
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Files:stat(path) end

---Reads a file as text. A file larger than allowed is refused, never cut.
---
---Needs `files.remote.read`.
---
---```lua
---local text, err = files:read_text("/etc/hosts")
---```
---@param path string an absolute path
---@param options? shellglow.ReadOptions limits
---@return string? text # the whole file
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Files:read_text(path, options) end

---Creates a file. An existing one is replaced only with `overwrite`.
---
---Needs `files.remote.write`.
---
---```lua
---files:write_text("/tmp/note", "hello", { overwrite = true })
---```
---@param path string an absolute path
---@param text string the new content
---@param options? shellglow.WriteOptions whether to replace
---@return boolean? done # true
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Files:write_text(path, text, options) end

---Creates a folder.
---
---Needs `files.remote.write`.
---
---```lua
---files:mkdir("/tmp/reports")
---```
---@param path string an absolute path
---@return boolean? done # true
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Files:mkdir(path) end

---Renames or moves a file. Nothing is replaced.
---
---Needs `files.remote.write`.
---
---```lua
---files:rename("/tmp/a", "/tmp/b")
---```
---@param from string an absolute path
---@param to string an absolute path
---@return boolean? done # true
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Files:rename(from, to) end

---SHA-256 of a file. Shellglow reads the file and works it out itself, so it needs no program on the server.
---
---Needs `files.remote.read`.
---
---```lua
---local sum = files:checksum("/etc/hosts")
---```
---@param path string an absolute path
---@return string? sha256 # lowercase hex
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Files:checksum(path) end

---Copies a file from the server to this computer.
---
---Needs `transfers.download`.
---
---```lua
---files:download("/etc/hosts", shellglow.params.folder .. "/hosts")
---```
---@param remote string an absolute path on the server
---@param path string an absolute path on this computer
---@param options? shellglow.WriteOptions whether to replace
---@return shellglow.Transfer? transfer # what was copied
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Files:download(remote, path, options) end

---Copies a file from this computer to the server.
---
---Needs `transfers.upload`.
---
---```lua
---files:upload(shellglow.params.file, "/tmp/upload")
---```
---@param path string an absolute path on this computer
---@param remote string an absolute path on the server
---@param options? shellglow.WriteOptions whether to replace
---@return shellglow.Transfer? transfer # what was copied
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Files:upload(path, remote, options) end

---The open terminals the person chose for this run. Others are never shown.
---
---Needs `sessions.output` or `sessions.interactive`.
---
---```lua
---local terminals = shellglow.terminal.list()
---```
---@return shellglow.TerminalInfo[]? terminals # the chosen terminals
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.terminal.list() end

---Takes control of a chosen terminal. Its tab shows that a script is using it.
---
---Needs `sessions.output` or `sessions.interactive`.
---
---```lua
---local t = shellglow.terminal.attach(shellglow.terminal.list()[1].id)
---```
---@param id string from `shellglow.terminal.list`
---@return shellglow.Terminal? terminal # the terminal
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.terminal.attach(id) end

---Types text. Refused while the terminal asks for a password.
---
---Needs `sessions.interactive`.
---
---```lua
---t:send("q")
---```
---@param text string what to type
---@return boolean? done # true
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Terminal:send(text) end

---Types text and Enter. Refused while the terminal asks for a password.
---
---Needs `sessions.interactive`.
---
---```lua
---t:send_line("show version")
---```
---@param text string what to type
---@return boolean? done # true
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Terminal:send_line(text) end

---Reads what the terminal shows.
---
---Needs `sessions.output`.
---
---```lua
---local text = t:read({ lines = 20 })
---```
---@param options? shellglow.TerminalReadOptions how much
---@return string? text # the last lines as plain text
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Terminal:read(options) end

---Waits until the terminal shows some text.
---
---Needs `sessions.output`.
---
---```lua
---t:wait_for("$ ", { timeout = 10 })
---```
---@param text string the text to wait for
---@param options? shellglow.WaitOptions how long
---@return shellglow.TerminalMatch? found # the text and the screen
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Terminal:wait_for(text, options) end

---Waits until the terminal shows a match.
---
---Needs `sessions.output`.
---
---```lua
---t:wait_for_pattern("[#$] $")
---```
---@param pattern string a regular expression
---@param options? shellglow.WaitOptions how long
---@return shellglow.TerminalMatch? found # what matched and the screen
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Terminal:wait_for_pattern(pattern, options) end

---Gives the terminal back. It stays open.
---
---```lua
---t:release()
---```
---@return boolean? done # true
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Terminal:release() end

---Lists an approved folder on this computer.
---
---Needs `files.local.read`.
---
---```lua
---local entries = shellglow.fs.list(shellglow.params.folder)
---```
---@param path string an absolute folder on this computer
---@return shellglow.FileEntry[]? entries # what is in it
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.fs.list(path) end

---Reads a file in an approved folder.
---
---Needs `files.local.read`.
---
---```lua
---local text = shellglow.fs.read_text(shellglow.params.file)
---```
---@param path string an absolute path
---@param options? shellglow.ReadOptions limits
---@return string? text # the whole file
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.fs.read_text(path, options) end

---Creates a file in an approved folder. An existing one is replaced only with `overwrite`.
---
---Needs `files.local.write`.
---
---```lua
---shellglow.fs.write_text(shellglow.params.folder .. "/out.txt", "hello")
---```
---@param path string an absolute path
---@param text string the new content
---@param options? shellglow.WriteOptions whether to replace
---@return boolean? done # true
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.fs.write_text(path, text, options) end

---Asks for text. Never ask for a password: scripts can't use one.
---
---```lua
---local name = shellglow.ui.input("Service name", "sshd")
---```
---@param prompt string the question
---@param default? string filled in already
---@return string? text # the answer
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.ui.input(prompt, default) end

---Asks for a number.
---
---```lua
---local days = shellglow.ui.number("Days", 30, { min = 1 })
---```
---@param prompt string the question
---@param default? number filled in already
---@param options? shellglow.NumberOptions the range
---@return number? number # the answer
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.ui.number(prompt, default, options) end

---Asks to choose one.
---
---```lua
---local env = shellglow.ui.select("Environment", { "dev", "prod" })
---```
---@param prompt string the question
---@param options string[] what to choose from
---@param default? string chosen already
---@return string? choice # the answer
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.ui.select(prompt, options, default) end

---Asks to choose any number.
---
---```lua
---local picked = shellglow.ui.multi_select("Checks", { "cpu", "disk" })
---```
---@param prompt string the question
---@param options string[] what to choose from
---@param default? string[] chosen already
---@return string[]? choices # the answers
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.ui.multi_select(prompt, options, default) end

---Asks for yes or no with a checkbox.
---
---```lua
---local all = shellglow.ui.checkbox("Include snapshots")
---```
---@param prompt string the question
---@param default? boolean ticked already
---@return boolean? on # the answer
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.ui.checkbox(prompt, default) end

---Asks to confirm.
---
---```lua
---if not shellglow.ui.confirm("Go on?") then return end
---```
---@param prompt string the question
---@return boolean? yes # the answer
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.ui.confirm(prompt) end

---Asks for a file to read. Choosing it allows the script to read it, if it has files.local.read.
---
---```lua
---local path = shellglow.ui.file("Host list")
---```
---@param prompt string the question
---@return string? path # the file
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.ui.file(prompt) end

---Asks where to save. Choosing it allows the script to write it, if it has files.local.write.
---
---```lua
---local path = shellglow.ui.save_file("Save as", "report.txt")
---```
---@param prompt string the question
---@param suggested? string a file name
---@return string? path # the file
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.ui.save_file(prompt, suggested) end

---Asks for a folder. Choosing it allows the script to use it, for what it may already do.
---
---```lua
---local folder = shellglow.ui.directory("Output folder")
---```
---@param prompt string the question
---@return string? path # the folder
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.ui.directory(prompt) end

---Shows a notification.
---
---Needs `notifications.show`.
---
---```lua
---shellglow.ui.notify("Finished")
---```
---@param message string what to say
---@return boolean? done # true
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.ui.notify(message) end

---Shows rows as a table.
---
---```lua
---shellglow.ui.table({ { host = "web01", up = true } })
---```
---@param rows table[] one table per row
---@param options? shellglow.ReportOptions title and column order
---@return boolean? done # true
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.ui.table(rows, options) end

---Shows progress. The same as `shellglow.progress`.
---
---```lua
---shellglow.ui.progress(3, 10, "Checking web03")
---```
---@param done number how much is done, or a fraction from 0 to 1 without a total
---@param total? number out of how much
---@param message? string what is happening
function shellglow.ui.progress(done, total, message) end

---Shows progress.
---
---```lua
---shellglow.progress(0.5)
---```
---@param done number how much is done, or a fraction from 0 to 1 without a total
---@param total? number out of how much
---@param message? string what is happening
function shellglow.progress(done, total, message) end

---Writes a debug line to the execution's output.
---
---```lua
---shellglow.log.debug("raw", { value = 3 })
---```
---@param message any what to say
---@param fields? table details, where `host` names the host it is about
function shellglow.log.debug(message, fields) end

---Writes a line to the execution's output.
---
---```lua
---shellglow.log.info("checked", { host = host.name })
---```
---@param message any what to say
---@param fields? table details, where `host` names the host it is about
function shellglow.log.info(message, fields) end

---Writes a warning to the execution's output.
---
---```lua
---shellglow.log.warn("disk is filling up")
---```
---@param message any what to say
---@param fields? table details, where `host` names the host it is about
function shellglow.log.warn(message, fields) end

---Writes an error to the execution's output. The script goes on.
---
---```lua
---shellglow.log.error(err.message)
---```
---@param message any what to say
---@param fields? table details, where `host` names the host it is about
function shellglow.log.error(message, fields) end

---Starts a report.
---
---```lua
---local report = shellglow.report.new({ title = "Uptime", columns = { "host", "uptime" } })
---```
---@param options? shellglow.ReportOptions title and column order
---@return shellglow.Report report # an empty report
function shellglow.report.new(options) end

---Adds a row.
---
---```lua
---report:add({ host = "web01", uptime = 12 })
---```
---@param row table<string, any> column name to value
---@return integer count # rows so far
function Report:add(row) end

---Sets which columns are shown, and their order.
---
---```lua
---report:columns({ "host", "uptime" })
---```
---@param names string[] in order
function Report:columns(names) end

---The rows so far.
---
---```lua
---local rows = report:rows()
---```
---@return table[] rows # every row
function Report:rows() end

---Shows the report as a table.
---
---```lua
---report:show()
---```
---@return boolean? done # true
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Report:show() end

---Saves as CSV. Text a spreadsheet would run as a formula is made harmless.
---
---Needs `reports.export`.
---
---```lua
---report:export_csv()
---```
---@param path? string an absolute path (without one a save dialog asks)
---@return string? path # where it was saved
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Report:export_csv(path) end

---Saves as JSON.
---
---Needs `reports.export`.
---
---```lua
---report:export_json()
---```
---@param path? string an absolute path (without one a save dialog asks)
---@return string? path # where it was saved
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Report:export_json(path) end

---Saves as a Markdown table.
---
---Needs `reports.export`.
---
---```lua
---report:export_markdown()
---```
---@param path? string an absolute path (without one a save dialog asks)
---@return string? path # where it was saved
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Report:export_markdown(path) end

---Saves as an HTML page without scripts.
---
---Needs `reports.export`.
---
---```lua
---report:export_html()
---```
---@param path? string an absolute path (without one a save dialog asks)
---@return string? path # where it was saved
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function Report:export_html(path) end

---Runs a function for each item, several at a time. Items take turns while they wait for servers: no two run Lua at the same moment.
---
---```lua
---local results, summary = shellglow.parallel(hosts, { concurrency = 5, timeout = 30 }, check)
---```
---@param items any[] what to work on
---@param options shellglow.ParallelOptions|nil how
---@param fn fun(item: any): any called once per item
---@return any[] results # what `fn` returned, in the order of the items (a failed item is `{ ok = false, index, error }`)
---@return shellglow.ParallelSummary summary # the counts
function shellglow.parallel(items, options, fn) end

---Turns a value into JSON.
---
---```lua
---local text = shellglow.json.encode({ a = 1 })
---```
---@param value any what to write
---@param options? shellglow.JsonOptions how
---@return string text # JSON
function shellglow.json.encode(value, options) end

---Reads JSON.
---
---```lua
---local value, err = shellglow.json.decode(out.stdout)
---```
---@param text string JSON
---@return any? value # the value
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.json.decode(text) end

---Reads CSV.
---
---```lua
---local rows = shellglow.csv.parse(text)
---```
---@param text string CSV
---@param options? shellglow.CsvOptions how
---@return table[]? rows # by column name, or by number without a header
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.csv.parse(text, options) end

---Writes CSV, with formulas made harmless.
---
---```lua
---local text = shellglow.csv.encode(rows)
---```
---@param rows table[] one table per row, whose keys are the column names (a row from `csv.parse` with `header = false` has numbers for keys: name its fields first)
---@param options? shellglow.ReportOptions column order
---@return string text # CSV
function shellglow.csv.encode(rows, options) end

---The time now.
---
---```lua
---local t = shellglow.time.now()
---```
---@return number seconds # since 1970, with a fraction
function shellglow.time.now() end

---The time now, in whole seconds.
---
---```lua
---local t = shellglow.time.unix()
---```
---@return integer seconds # since 1970
function shellglow.time.unix() end

---Formats a time.
---
---```lua
---local day = shellglow.time.format(nil, "%Y-%m-%d")
---```
---@param time? number seconds since 1970, now without it
---@param format? string as `strftime`, with `%Y %y %m %d %e %H %I %M %S %p %j %a %A %b %B %F %T %X %x %c %z %Z %%`. Any other conversion is an error
---@param options? shellglow.TimeOptions in which zone
---@return string text # the formatted time
function shellglow.time.format(time, format, options) end

---Formats a time for machines.
---
---```lua
---local stamp = shellglow.time.iso()
---```
---@param time? number seconds since 1970, now without it
---@return string text # as RFC 3339, in UTC
function shellglow.time.iso(time) end

---Reads a date and time.
---
---```lua
---local t = shellglow.time.parse("2026-01-31T12:00:00Z")
---```
---@param text string RFC 3339, or `2026-01-31 12:00` in UTC
---@return integer? seconds # since 1970
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.time.parse(text) end

---Splits text at a plain separator.
---
---```lua
---local parts = shellglow.str.split("a,b")
---```
---@param text string the text
---@param separator? string `,` without it
---@return string[] parts # the parts
function shellglow.str.split(text, separator) end

---Removes space from both ends.
---
---```lua
---local name = shellglow.str.trim(" a ")
---```
---@param text string the text
---@return string trimmed # without space around it
function shellglow.str.trim(text) end

---Removes space from the start.
---
---```lua
---local name = shellglow.str.ltrim(" a")
---```
---@param text string the text
---@return string trimmed # without space before it
function shellglow.str.ltrim(text) end

---Removes space from the end.
---
---```lua
---local name = shellglow.str.rtrim("a ")
---```
---@param text string the text
---@return string trimmed # without space after it
function shellglow.str.rtrim(text) end

---Whether text starts with a prefix.
---
---```lua
---local web = shellglow.str.starts_with(host.name, "web")
---```
---@param text string the text
---@param prefix string what to look for
---@return boolean yes # whether it does
function shellglow.str.starts_with(text, prefix) end

---Whether text ends with a suffix.
---
---```lua
---local lua = shellglow.str.ends_with("a.lua", ".lua")
---```
---@param text string the text
---@param suffix string what to look for
---@return boolean yes # whether it does
function shellglow.str.ends_with(text, suffix) end

---Whether text holds a part, as plain text.
---
---```lua
---local dotted = shellglow.str.contains("a.b", ".")
---```
---@param text string the text
---@param part string what to look for
---@return boolean yes # whether it does
function shellglow.str.contains(text, part) end

---Splits text into lines.
---
---```lua
---for _, line in ipairs(shellglow.str.lines(out.stdout)) do print(line) end
---```
---@param text string the text
---@return string[] lines # without line ends
function shellglow.str.lines(text) end

---Fills text with spaces to a width.
---
---```lua
---local cell = shellglow.str.pad("a", 10)
---```
---@param text string the text
---@param width integer in characters
---@param right? boolean fill after the text (true)
---@return string padded # the filled text
function shellglow.str.pad(text, width, right) end

---Whether a regular expression matches. Runs in linear time.
---
---```lua
---local web = shellglow.re.is_match("^web\\d+$", host.name)
---```
---@param pattern string a regular expression
---@param text string the text
---@return boolean yes # whether it matches
function shellglow.re.is_match(pattern, text) end

---The first match and where it is.
---
---```lua
---local m = shellglow.re.find("\\d+", "web01")
---```
---@param pattern string a regular expression
---@param text string the text
---@return shellglow.RegexMatch? match # nil without a match
function shellglow.re.find(pattern, text) end

---Every match.
---
---```lua
---local numbers = shellglow.re.find_all("\\d+", "1 2 3")
---```
---@param pattern string a regular expression
---@param text string the text
---@param limit? integer at most this many
---@return string[] matches # the text of each match
function shellglow.re.find_all(pattern, text, limit) end

---The groups of the first match.
---
---```lua
---local c = shellglow.re.captures("(?<major>\\d+)\\.(\\d+)", "5.4")
---```
---@param pattern string a regular expression
---@param text string the text
---@return table? groups # by number and by name, with all of it in `match` (nil without a match)
function shellglow.re.captures(pattern, text) end

---Replaces matches.
---
---```lua
---local one = shellglow.re.replace("\\s+", "a  b", " ")
---```
---@param pattern string a regular expression
---@param text string the text
---@param with string the new text, where `$1` and `$name` are groups
---@param limit? integer at most this many
---@return string replaced # the new text
function shellglow.re.replace(pattern, text, with, limit) end

---Splits text at each match.
---
---```lua
---local words = shellglow.re.split("\\s+", line)
---```
---@param pattern string a regular expression
---@param text string the text
---@return string[] parts # the parts
function shellglow.re.split(pattern, text) end

---Writes Base64.
---
---```lua
---local text = shellglow.base64.encode("hi")
---```
---@param data string any bytes
---@return string text # Base64
function shellglow.base64.encode(data) end

---Reads Base64.
---
---```lua
---local data = shellglow.base64.decode("aGk=")
---```
---@param text string Base64
---@return string? data # the bytes
---@return shellglow.ScriptError? err # why it failed, when the first value is nil
function shellglow.base64.decode(text) end

---A new random UUID.
---
---```lua
---local id = shellglow.uuid()
---```
---@return string id # version 4
function shellglow.uuid() end

---SHA-256.
---
---```lua
---local sum = shellglow.hash.sha256(text)
---```
---@param data string any bytes
---@return string hex # lowercase hex
function shellglow.hash.sha256(data) end

---SHA-512.
---
---```lua
---local sum = shellglow.hash.sha512(text)
---```
---@param data string any bytes
---@return string hex # lowercase hex
function shellglow.hash.sha512(data) end

---Waits. Cancelling ends it at once.
---
---```lua
---shellglow.sleep(1)
---```
---@param seconds number at most 60 at once
function shellglow.sleep(seconds) end

---Starts a timer.
---
---```lua
---local t = shellglow.timer()
---```
---@return shellglow.Timer timer # running
function shellglow.timer() end

---Seconds since the timer started.
---
---```lua
---print(t:elapsed())
---```
---@return number seconds # with a fraction
function Timer:elapsed() end

---Milliseconds since the timer started.
---
---```lua
---print(t:elapsed_ms())
---```
---@return integer milliseconds # in whole numbers
function Timer:elapsed_ms() end

---Raises an error with a code. It never returns.
---
---```lua
---shellglow.error("not_ready", "the service isn't up")
---```
---@param code string a stable code
---@param message? string for people
function shellglow.error(code, message) end

---Any caught error as a code and a message.
---
---```lua
---local ok, e = pcall(check); if not ok then print(shellglow.errors.of(e).code) end
---```
---@param caught any what `pcall` gave
---@return shellglow.ScriptError error # its code and message
function shellglow.errors.of(caught) end

return shellglow
