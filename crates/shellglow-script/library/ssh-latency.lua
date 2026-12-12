-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.ssh-latency
-- @name SSH connection latency
-- @description How long signing in and a round trip take for each selected host, one host after another so they don't slow each other.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh
-- @tags ssh network latency
-- @readonly
-- @parameter samples integer 3 min=1 max=20 label="Round trips per host"
--
-- Changes nothing on the servers.

local hosts = shellglow.hosts.selected()
if not hosts or #hosts == 0 then
    shellglow.error("no_hosts", "Select at least one host first.")
end

local report = shellglow.report.new({
    title = "SSH latency",
    columns = { "host", "status", "connect_ms", "round_trip_ms", "best_ms", "worst_ms" },
})
local failed = 0

for i, host in ipairs(hosts) do
    shellglow.progress(i - 1, #hosts, host.name)
    local timer = shellglow.timer()
    local session, err = shellglow.sessions.connect(host, { timeout = 15 })
    if session then
        local row = { host = host.name, status = "ok", connect_ms = timer:elapsed_ms() }
        local total, count = 0, 0
        for _ = 1, shellglow.params.samples do
            local trip = shellglow.timer()
            -- A command that does nothing: what is left is the network, and starting a shell.
            local out, problem = session:execute("true", { timeout = 10 })
            if not out then
                row.status = "failed: " .. problem.code
                failed = failed + 1
                break
            end
            local ms = trip:elapsed_ms()
            total, count = total + ms, count + 1
            row.best_ms = math.min(row.best_ms or ms, ms)
            row.worst_ms = math.max(row.worst_ms or ms, ms)
        end
        row.round_trip_ms = count > 0 and math.floor(total / count + 0.5) or nil
        session:disconnect()
        report:add(row)
    else
        failed = failed + 1
        shellglow.log.error(host.name .. ": " .. err.message, { host = host.name })
        report:add({ host = host.name, status = "failed: " .. err.code })
    end
end
shellglow.progress(#hosts, #hosts)
report:show()
return { hosts = #hosts, failed = failed, rows = report:rows() }
