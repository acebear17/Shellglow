-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.proxmox-nodes
-- @name Proxmox nodes
-- @description State, processor, memory and uptime of every node in a Proxmox VE cluster. Select one host of each cluster; its account needs to be allowed to run pvesh.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh
-- @tags proxmox virtualisation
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
    title = "Proxmox nodes",
    columns = { "host", "node", "status", "cpu_percent", "cpus", "memory_percent", "memory_gb", "uptime_days" },
})

local function collect(session)
    local nodes, err = shellglow.json.decode(run(session, "pvesh get /nodes --output-format json"))
    if not nodes then
        shellglow.error("unexpected_output", "pvesh didn't answer with JSON: " .. err.message)
    end
    local rows = {}
    for _, node in ipairs(nodes) do
        -- A node that is offline has no figures.
        rows[#rows + 1] = {
            node = node.node,
            status = node.status,
            cpu_percent = node.cpu and math.floor(node.cpu * 100 + 0.5),
            cpus = node.maxcpu,
            memory_percent = node.mem and node.maxmem and math.floor(node.mem * 100 / node.maxmem + 0.5),
            memory_gb = node.maxmem and math.floor(node.maxmem / 1073741824 + 0.5),
            uptime_days = node.uptime and math.floor(node.uptime / 86400),
        }
    end
    table.sort(rows, function(a, b) return tostring(a.node) < tostring(b.node) end)
    return rows
end

return each_host(report, collect)
