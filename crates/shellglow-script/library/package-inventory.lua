-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.package-inventory
-- @name Package versions
-- @description The installed version of chosen packages on each selected host. Works with dpkg, rpm, pacman and apk.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh
-- @tags linux packages inventory
-- @readonly
-- @parameter packages string "openssl openssh-server curl" label="Packages"
--
-- Changes nothing on the servers.

local hosts = shellglow.hosts.selected()
if not hosts or #hosts == 0 then
    shellglow.error("no_hosts", "Select at least one host first.")
end

-- Runs one command and returns what it printed. A failure raises, and becomes this host's error.
local function run(session, command)
    local out, err = session:execute(command, { timeout = 20 })
    if not out then
        shellglow.error(err.code, err.message)
    end
    if out.exit_code ~= 0 then
        local why = shellglow.str.trim(out.stderr)
        shellglow.error("command.failed", why ~= "" and why or "exit code " .. tostring(out.exit_code))
    end
    if out.truncated then
        shellglow.error("command.failed", "the output was too long, and part of it is missing")
    end
    return out.stdout
end

-- Connects to every host, a few at a time. `collect` returns rows for the report; a host that fails is logged
-- and listed, and the others go on.
local function each_host(report, collect)
    local results = shellglow.parallel(hosts, { concurrency = 5, timeout = 60 }, function(host)
        local session, err = shellglow.sessions.connect(host, { timeout = 15 })
        if not session then
            shellglow.error(err.code, err.message)
        end
        local ok, rows = pcall(collect, session, host)
        session:disconnect()
        if not ok then
            error(rows, 0)
        end
        return { rows = rows }
    end)
    local failed = 0
    for i, result in ipairs(results) do
        local name = hosts[i].name
        if result.rows then
            for _, row in ipairs(result.rows) do
                row.host = name
                report:add(row)
            end
        else
            failed = failed + 1
            shellglow.log.error(name .. ": " .. result.error.message, { host = name })
            report:add({ host = name, status = "failed: " .. result.error.code })
        end
    end
    report:show()
    return { hosts = #hosts, failed = failed, rows = report:rows() }
end

-- The names go into a command line, so only what a package name can hold is accepted.
local wanted = {}
for name in shellglow.params.packages:gmatch("[^%s,]+") do
    if not name:match("^%w[%w+._%-]*$") then
        shellglow.error("invalid_argument", "'" .. name .. "' isn't a package name")
    end
    wanted[#wanted + 1] = name
end
if #wanted == 0 then
    shellglow.error("invalid_argument", "Name at least one package.")
end
local names = table.concat(wanted, " ")

local report = shellglow.report.new({ title = "Packages", columns = { "host", "package", "version", "status", "manager" } })

-- Each manager prints one package per line; what isn't installed goes to the error output or has no version.
-- dpkg still knows packages that were removed, so it is asked for their state too.
local command = "if command -v dpkg-query >/dev/null 2>&1; then echo dpkg; dpkg-query -W -f='${Package} ${Version} ${db:Status-Abbrev}\\n' " .. names
    .. "; elif command -v rpm >/dev/null 2>&1; then echo rpm; rpm -q --qf '%{NAME} %{VERSION}-%{RELEASE}\\n' " .. names
    .. "; elif command -v pacman >/dev/null 2>&1; then echo pacman; pacman -Q " .. names
    .. "; elif command -v apk >/dev/null 2>&1; then echo apk; apk info -v -e " .. names
    .. "; else echo none; fi 2>/dev/null; true"

local function collect(session)
    local lines = shellglow.str.lines(run(session, command))
    local manager = lines[1]
    if not manager or manager == "none" then
        shellglow.error("unsupported", "this host has no package manager this script knows")
    end
    local versions = {}
    for i = 2, #lines do
        local name, version
        if manager == "apk" then
            -- openssl-3.1.4-r5: a name may have `-` and digits too, so look for the ones asked for.
            for _, want in ipairs(wanted) do
                if lines[i]:sub(1, #want + 1) == want .. "-" then
                    local rest = lines[i]:sub(#want + 2):match("^%d[^%s%-]*%-r%d+$")
                    if rest then name, version = want, rest end
                end
            end
        elseif manager == "dpkg" then
            -- The second letter of its state is `i` when it is installed (`ii`, or `hi` when held).
            name, version = lines[i]:match("^(%S+) (%S+) %Si%s*$")
        else
            name, version = lines[i]:match("^(%S+) (%S+)$")
        end
        if name then versions[name] = version end
    end
    local rows = {}
    for _, name in ipairs(wanted) do
        rows[#rows + 1] = {
            package = name,
            version = versions[name],
            status = versions[name] and "installed" or "not installed",
            manager = manager,
        }
    end
    return rows
end

return each_host(report, collect)
