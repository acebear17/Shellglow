-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.disk-utilisation
-- @name Disk utilisation
-- @description How full each disk of the selected hosts is.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh
-- @tags linux disk
-- @readonly
-- @parameter warn integer 80 min=1 max=100 label="Warn at (percent)"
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
    title = "Disk utilisation",
    columns = { "host", "mount", "size_gb", "used_percent", "status", "device" },
})
-- Not disks: memory, and images that are always full.
local skip = { tmpfs = true, devtmpfs = true, overlay = true, udev = true, none = true, shm = true }

local function collect(session)
    local rows = {}
    for _, line in ipairs(shellglow.str.lines(run(session, "df -P -k"))) do
        local device, size, used, mount = line:match("^(%S+)%s+(%d+)%s+%d+%s+%-?%d+%s+(%d+)%%%s+(.+)$")
        if device and not skip[device] and not device:find("^/dev/loop") then
            used = tonumber(used)
            rows[#rows + 1] = {
                mount = mount,
                device = device,
                size_gb = math.floor(tonumber(size) / 1048576 * 10 + 0.5) / 10,
                used_percent = used,
                status = used >= shellglow.params.warn and "high" or "ok",
            }
        end
    end
    return rows
end

return each_host(report, collect)
