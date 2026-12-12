-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.failed-services
-- @name Failed services
-- @description Services systemd reports as failed on each selected host.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh
-- @tags linux systemd services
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

local report = shellglow.report.new({ title = "Failed services", columns = { "host", "unit", "description", "status" } })

local function collect(session)
    local rows = {}
    local command = "systemctl list-units --state=failed --no-legend --plain --no-pager"
    for _, line in ipairs(shellglow.str.lines(run(session, command))) do
        -- nginx.service loaded failed failed A high performance web server
        -- Some versions still put a dot in front.
        local unit, description = line:gsub("^%s*●%s*", ""):match("^%s*(%S+)%s+%S+%s+%S+%s+%S+%s*(.*)$")
        if unit then
            rows[#rows + 1] = { unit = unit, description = description, status = "failed" }
        end
    end
    if #rows == 0 then
        rows[1] = { status = "ok" }
    end
    return rows
end

return each_host(report, collect)
