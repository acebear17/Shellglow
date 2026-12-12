-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.service-status
-- @name Service status
-- @description Whether a systemd service runs, and starts with the system, on each selected host.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh
-- @tags linux systemd services
-- @readonly
-- @parameter service string ssh label="Service name"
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

local service = shellglow.params.service
-- The name goes into a command line, so only what a unit name can hold is accepted: letters, digits, a few
-- signs, and other characters as systemd writes them (`\x2d`).
if not service:gsub("\\x%x%x", "_"):match("^[%w@._:][%w@._:%-]*$") then
    shellglow.error("invalid_argument", "that isn't a service name")
end
local report = shellglow.report.new({
    title = "Service " .. service,
    columns = { "host", "status", "detail", "starts_with_system", "found" },
})

local function collect(session)
    local command = "systemctl show --property=LoadState,ActiveState,SubState,UnitFileState -- '" .. service .. "'"
    local state = {}
    for key, value in run(session, command):gmatch("(%w+)=([^\n]*)") do
        state[key] = value
    end
    return { {
        status = state.ActiveState,
        detail = state.SubState,
        starts_with_system = state.UnitFileState ~= "" and state.UnitFileState or "no",
        found = state.LoadState == "loaded",
    } }
end

return each_host(report, collect)
