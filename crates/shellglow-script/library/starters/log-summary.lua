-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.start.log-summary
-- @name Summarise a log
-- @description Reads a made-up web server log, counts requests and errors for each path, and shows the result as a table. Needs no permission and reaches nothing.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @tags start logs report
-- @readonly
-- @parameter slow_ms integer 500 min=1 max=60000 label="Slow from (ms)" description="A request that took at least this long counts as slow."
--
-- The log is made up here, so the script can be run as it is. To use it on a real log, read the text with
-- `session:execute("tail -n 1000 /var/log/nginx/access.log")` instead, which needs the permissions
-- sessions.connect and sessions.execute.

local log = [[
2026-03-02T09:14:01Z GET /api/orders 200 41ms
2026-03-02T09:14:02Z GET /api/orders 200 38ms
2026-03-02T09:14:02Z POST /api/orders 201 122ms
2026-03-02T09:14:03Z GET /api/customers/17 200 19ms
2026-03-02T09:14:05Z GET /api/reports/monthly 200 1840ms
2026-03-02T09:14:06Z GET /api/orders 500 12ms
2026-03-02T09:14:07Z GET /health 200 1ms
2026-03-02T09:14:08Z GET /api/reports/monthly 504 30000ms
2026-03-02T09:14:09Z POST /api/orders 201 97ms
2026-03-02T09:14:11Z GET /api/customers/99 404 8ms
2026-03-02T09:14:12Z GET /health 200 1ms
2026-03-02T09:14:13Z GET /api/orders 200 44ms
this line is not a request
2026-03-02T09:14:15Z GET /api/reports/monthly 200 2210ms
2026-03-02T09:14:16Z GET /api/customers/17 200 21ms
]]

local slow_from = shellglow.params.slow_ms
local pattern = "^(?<time>\\S+) (?<method>[A-Z]+) (?<path>\\S+) (?<status>\\d{3}) (?<ms>\\d+)ms$"

-- One entry for each path, in the order the paths first appear.
local paths, order, skipped = {}, {}, 0
for _, line in ipairs(shellglow.str.lines(log)) do
    local found = shellglow.re.captures(pattern, line)
    if found then
        -- Customer 17 and customer 99 are the same kind of request.
        local path = shellglow.re.replace("/\\d+$", found.path, "/:id")
        local entry = paths[path]
        if not entry then
            entry = { path = path, requests = 0, errors = 0, slow = 0, total_ms = 0, worst_ms = 0 }
            paths[path] = entry
            order[#order + 1] = entry
        end
        local ms, status = tonumber(found.ms), tonumber(found.status)
        entry.requests = entry.requests + 1
        entry.total_ms = entry.total_ms + ms
        entry.worst_ms = math.max(entry.worst_ms, ms)
        if status >= 500 then entry.errors = entry.errors + 1 end
        if ms >= slow_from then entry.slow = entry.slow + 1 end
    elseif shellglow.str.trim(line) ~= "" then
        skipped = skipped + 1
        shellglow.log.warn("Not a request, left out: " .. line)
    end
end

-- The paths that need attention first.
table.sort(order, function(a, b)
    if a.errors ~= b.errors then return a.errors > b.errors end
    if a.slow ~= b.slow then return a.slow > b.slow end
    return a.path < b.path
end)

local report = shellglow.report.new({
    title = "Requests by path",
    columns = { "path", "requests", "errors", "slow", "average ms", "worst ms", "state" },
})
local requests, errors = 0, 0
for _, entry in ipairs(order) do
    requests = requests + entry.requests
    errors = errors + entry.errors
    local state = "ok"
    if entry.errors > 0 then
        state = "failing"
    elseif entry.slow > 0 then
        state = "slow"
    end
    report:add({
        path = entry.path,
        requests = entry.requests,
        errors = entry.errors,
        slow = entry.slow,
        ["average ms"] = math.floor(entry.total_ms / entry.requests + 0.5),
        ["worst ms"] = entry.worst_ms,
        state = state,
    })
end
report:show()

local share = requests > 0 and errors * 100 / requests or 0
shellglow.log.info(string.format("%d requests, %d server errors (%.1f%%), %d lines left out", requests, errors, share, skipped))
if errors > 0 then
    shellglow.log.error("Failing most: " .. order[1].path)
end

return { requests = requests, errors = errors, skipped = skipped, paths = #order }
