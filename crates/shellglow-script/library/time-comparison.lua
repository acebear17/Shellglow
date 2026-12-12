-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.time-comparison
-- @name Time and time zone comparison
-- @description The clock and time zone of each selected host, and how far each clock is from this computer's.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh
-- @tags linux time ntp
-- @readonly
-- @parameter tolerance integer 5 min=1 max=3600 label="Warn at (seconds off)"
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
    title = "Clocks",
    columns = { "host", "time", "zone", "offset", "seconds_off", "synchronised", "status" },
})

local function collect(session)
    local before = shellglow.time.now()
    local out = run(session, "date '+%s %z %Z %Y-%m-%dT%H:%M:%S'")
    local after = shellglow.time.now()
    local clock, offset, zone, shown = out:match("^(%d+) (%S+) (%S+) (%S+)")
    if not clock then
        shellglow.error("unexpected_output", "this host's date command answers in another form")
    end
    -- The host looked at its clock about half way through, and left out the fraction.
    local off = tonumber(clock) + 0.5 - (before + after) / 2
    off = off < 0 and math.ceil(off) or math.floor(off)

    -- Only systemd knows these; without it the report says less.
    local name, synchronised = zone, "unknown"
    local more = session:execute("timedatectl show --property=Timezone,NTPSynchronized", { timeout = 10 })
    if more and more.exit_code == 0 then
        name = more.stdout:match("Timezone=(%S+)") or name
        synchronised = more.stdout:match("NTPSynchronized=(%S+)") or synchronised
    end
    return { {
        time = shown,
        zone = name,
        offset = offset,
        seconds_off = off,
        synchronised = synchronised,
        status = math.abs(off) >= shellglow.params.tolerance and "clock is off" or "ok",
    } }
end

local result = each_host(report, collect)

-- Hosts in different zones are easy to miss when comparing logs.
local zones, seen = {}, {}
for _, row in ipairs(result.rows) do
    if row.offset and not seen[row.offset] then
        seen[row.offset] = true
        zones[#zones + 1] = row.offset
    end
end
if #zones > 1 then
    table.sort(zones)
    shellglow.log.warn("The hosts are in different time zones: " .. table.concat(zones, ", "))
end
result.offsets = #zones
return result
