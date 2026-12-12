-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.linux-health
-- @name Linux health check
-- @description Load, memory, root disk and uptime of each selected host, with a warning where one is high.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh
-- @tags linux health
-- @readonly
-- @parameter warn integer 85 min=1 max=100 label="Warn at (percent)"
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

local warn = shellglow.params.warn
local report = shellglow.report.new({
    title = "Linux health",
    columns = { "host", "status", "load", "cpus", "memory_percent", "disk_percent", "uptime_days" },
})

local function collect(session)
    local load = tonumber(run(session, "cat /proc/loadavg"):match("^(%S+)"))
    local cpus = tonumber(run(session, "nproc"):match("%d+"))
    local meminfo = run(session, "cat /proc/meminfo")
    local function kb(name) return tonumber(meminfo:match("%f[%w]" .. name .. ":%s+(%d+)")) end
    -- Kernels before 3.14 have no MemAvailable.
    local available = kb("MemAvailable") or (kb("MemFree") or 0) + (kb("Buffers") or 0) + (kb("Cached") or 0)
    local disk = tonumber(run(session, "df -P /"):match("(%d+)%%"))
    local uptime = tonumber(run(session, "cat /proc/uptime"):match("^(%S+)"))

    local total = kb("MemTotal")
    local memory = total and math.floor((total - available) * 100 / total + 0.5)
    local high = {}
    if load and cpus and load * 100 / cpus >= warn then high[#high + 1] = "load" end
    if memory and memory >= warn then high[#high + 1] = "memory" end
    if disk and disk >= warn then high[#high + 1] = "disk" end
    return { {
        status = #high == 0 and "ok" or "high " .. table.concat(high, ", "),
        load = load,
        cpus = cpus,
        memory_percent = memory,
        disk_percent = disk,
        uptime_days = uptime and math.floor(uptime / 86400),
    } }
end

return each_host(report, collect)
