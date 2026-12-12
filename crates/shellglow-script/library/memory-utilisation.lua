-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.memory-utilisation
-- @name Memory utilisation
-- @description Memory and swap in use on each selected host.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh
-- @tags linux memory
-- @readonly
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
    title = "Memory utilisation",
    columns = { "host", "total_mb", "used_mb", "used_percent", "swap_total_mb", "swap_used_mb", "status" },
})

local function collect(session)
    local kb = {}
    for name, value in run(session, "cat /proc/meminfo"):gmatch("([%w_()]+):%s+(%d+)") do
        kb[name] = tonumber(value)
    end
    if not kb.MemTotal then
        shellglow.error("unexpected_output", "this host has no /proc/meminfo in the usual form")
    end
    -- Kernels before 3.14 have no MemAvailable.
    local available = kb.MemAvailable or (kb.MemFree or 0) + (kb.Buffers or 0) + (kb.Cached or 0)
    local used = kb.MemTotal - available
    return { {
        total_mb = kb.MemTotal // 1024,
        used_mb = used // 1024,
        used_percent = math.floor(used * 100 / kb.MemTotal + 0.5),
        swap_total_mb = (kb.SwapTotal or 0) // 1024,
        swap_used_mb = ((kb.SwapTotal or 0) - (kb.SwapFree or 0)) // 1024,
        status = "ok",
    } }
end

return each_host(report, collect)
