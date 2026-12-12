-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.network-device-versions
-- @name Network device versions
-- @description Model and software version of switches and routers that answer 'show version': Cisco IOS, IOS XE and NX-OS, Arista EOS and Juniper Junos.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh
-- @tags network inventory cisco arista juniper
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
    title = "Network devices",
    columns = { "host", "system", "version", "model", "uptime", "status" },
})

-- The first that matches names the system. Order matters: NX-OS and IOS XE mention IOS too.
local systems = {
    { name = "Cisco NX-OS", is = "Nexus Operating System", version = { "NXOS: version (%S+)", "system:%s+version (%S+)" },
      model = { "cisco (Nexus[^\n]-) [Cc]hassis" }, uptime = { "Kernel uptime is ([^\n]+)" } },
    { name = "Cisco IOS XE", is = "IOS.XE", version = { "Cisco IOS XE Software, Version (%S+)", "Version ([^,%s]+)" },
      model = { "[Cc]isco (%S+) %([^\n]-%) processor" }, uptime = { " uptime is ([^\n]+)" } },
    { name = "Cisco IOS", is = "Cisco IOS Software", version = { "Version ([^,%s]+)" },
      model = { "[Cc]isco (%S+) %([^\n]-%) processor" }, uptime = { " uptime is ([^\n]+)" } },
    { name = "Arista EOS", is = "Arista", version = { "Software image version: (%S+)" },
      model = { "Arista (%S+)" }, uptime = { "Uptime:%s+([^\n]+)" } },
    { name = "Juniper Junos", is = "Junos", version = { "Junos: (%S+)" }, model = { "Model: (%S+)" }, uptime = {} },
}

local function first(text, patterns)
    for _, pattern in ipairs(patterns) do
        local found = text:match(pattern)
        if found then return (found:gsub("%s+$", "")) end
    end
end

local function collect(session)
    -- Not `run`: many of these devices send no exit code, or one that means nothing.
    local out, err = session:execute("show version", { timeout = 30 })
    if not out then
        shellglow.error(err.code, err.message)
    end
    local text = out.stdout:gsub("\r", "")
    for _, system in ipairs(systems) do
        if text:find(system.is) then
            return { {
                system = system.name,
                version = first(text, system.version),
                model = first(text, system.model),
                uptime = first(text, system.uptime),
                status = "ok",
            } }
        end
    end
    shellglow.error("unexpected_output", "this device's answer to 'show version' isn't known")
end

return each_host(report, collect)
