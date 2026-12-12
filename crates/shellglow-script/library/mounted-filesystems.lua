-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.mounted-filesystems
-- @name Mounted filesystems
-- @description What is mounted where on each selected host, and which of it is read-only.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh
-- @tags linux disk inventory
-- @readonly
-- @parameter virtual boolean false label="Include virtual filesystems"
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

local report = shellglow.report.new({
    title = "Mounted filesystems",
    columns = { "host", "mount", "device", "type", "access", "status" },
})
-- Filesystems with no storage behind them.
local virtual = {}
for name in ([[autofs binfmt_misc bpf cgroup cgroup2 configfs debugfs devpts devtmpfs efivarfs fusectl hugetlbfs
    mqueue nsfs overlay proc pstore ramfs rpc_pipefs securityfs sysfs tmpfs tracefs]]):gmatch("%S+") do
    virtual[name] = true
end

-- A space in a path is written `\040`.
local function plain(text)
    return (text:gsub("\\(%d%d%d)", function(octal) return string.char(tonumber(octal, 8)) end))
end

local function collect(session)
    local rows = {}
    for _, line in ipairs(shellglow.str.lines(run(session, "cat /proc/mounts"))) do
        local device, mount, kind, options = line:match("^(%S+) (%S+) (%S+) (%S+)")
        if device and (shellglow.params.virtual or not virtual[kind]) then
            rows[#rows + 1] = {
                mount = plain(mount),
                device = plain(device),
                type = kind,
                access = ("," .. options .. ","):find(",ro,", 1, true) and "read-only" or "read-write",
                status = "ok",
            }
        end
    end
    return rows
end

return each_host(report, collect)
