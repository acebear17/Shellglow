-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.certificate-expiration
-- @name Certificate expiration
-- @description Certificates in a folder of each selected host, and the days until they expire. Needs openssl there.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @protocol ssh
-- @tags linux tls certificates
-- @readonly
-- @parameter folder string /etc/letsencrypt/live label="Folder on the hosts"
-- @parameter warn_days integer 30 min=0 max=3650 label="Warn before (days)"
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
    title = "Certificates",
    columns = { "host", "file", "expires", "days_left", "status" },
})
local months = { Jan = 1, Feb = 2, Mar = 3, Apr = 4, May = 5, Jun = 6, Jul = 7, Aug = 8, Sep = 9, Oct = 10, Nov = 11, Dec = 12 }

-- Any text as one shell word.
local function quoted(text)
    return "'" .. text:gsub("'", "'\\''") .. "'"
end

-- A folder whose name starts with `-` mustn't be read as an option of `find`.
local folder = shellglow.params.folder:gsub("^%-", "./-")

-- Only the public certificate is read: openssl prints nothing but its end date. A folder that can't be searched
-- fails, rather than looking like one without certificates. After 200 files it stops, and says so.
local command = [[command -v openssl >/dev/null 2>&1 || { echo "openssl isn't installed" >&2; exit 1; }; ]]
    .. "l=$(find -L " .. quoted(folder)
    .. [[ -maxdepth 3 -type f \( -name '*.pem' -o -name '*.crt' -o -name '*.cer' \)) || exit 1; n=0; ]]
    .. [[printf '%s\n' "$l" | while IFS= read -r f; do [ -n "$f" ] || continue; ]]
    .. [[n=$((n+1)); if [ $n -gt 200 ]; then echo more; break; fi; ]]
    .. [[e=$(openssl x509 -noout -enddate -in "$f" 2>/dev/null) && printf '%s\t%s\n' "$e" "$f"; done; true]]

local function collect(session)
    local rows, more = {}, false
    for _, line in ipairs(shellglow.str.lines(run(session, command))) do
        more = more or line == "more"
        -- notAfter=Mar  3 12:00:00 2027 GMT
        local month, day, clock, year, file = line:match("^notAfter=(%a+)%s+(%d+)%s+(%S+)%s+(%d+)%s+GMT\t(.+)$")
        if month and months[month] then
            local expires = shellglow.time.parse(string.format("%s-%02d-%02dT%sZ", year, months[month], tonumber(day), clock))
            local left = math.floor((expires - shellglow.time.now()) / 86400)
            local status = left < 0 and "expired" or left <= shellglow.params.warn_days and "expires soon" or "ok"
            rows[#rows + 1] = {
                file = file,
                expires = shellglow.time.format(expires, "%Y-%m-%d", { utc = true }),
                days_left = left,
                status = status,
            }
        end
    end
    if #rows == 0 then
        rows[1] = { status = "no certificates found" }
    end
    if more then
        rows[#rows + 1] = { status = "incomplete: only the first 200 files were read" }
    end
    return rows
end

return each_host(report, collect)
