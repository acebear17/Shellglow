-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.compare-file-checksum
-- @name Compare a file's checksum
-- @description Whether one file is the same on every selected host, by its SHA-256. The file is read through the connection, so a large one takes a while.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission files.remote.read
-- @protocol ssh
-- @tags files compare
-- @readonly
-- @parameter path string /etc/hosts label="File on the hosts"
--
-- Changes nothing on the servers.

local hosts = shellglow.hosts.selected() or {}
if #hosts < 2 then
    shellglow.error("invalid_argument", "Select at least two hosts to compare.")
end
local path = shellglow.params.path
local report = shellglow.report.new({ title = "Checksum of " .. path, columns = { "host", "status", "size", "sha256" } })

local results = shellglow.parallel(hosts, { concurrency = 5, timeout = 120 }, function(host)
    local session, err = shellglow.sessions.connect(host, { timeout = 15 })
    if not session then
        shellglow.error(err.code, err.message)
    end
    local files = session:files()
    local about, problem = files:stat(path)
    local sum
    if about then
        sum, problem = files:checksum(path)
    end
    session:disconnect()
    if not sum then
        shellglow.error(problem.code, problem.message)
    end
    return { size = about.size, sha256 = sum }
end)

-- The version most hosts have is taken for the usual one. With a tie, the one seen first.
local count, usual = {}, nil
for _, result in ipairs(results) do
    if result.sha256 then
        count[result.sha256] = (count[result.sha256] or 0) + 1
    end
end
for _, result in ipairs(results) do
    if result.sha256 and (not usual or count[result.sha256] > count[usual]) then
        usual = result.sha256
    end
end

local failed, versions = 0, 0
for _ in pairs(count) do versions = versions + 1 end
for i, result in ipairs(results) do
    local name = hosts[i].name
    if result.sha256 then
        report:add({
            host = name,
            status = result.sha256 == usual and "same" or "different",
            size = result.size,
            sha256 = result.sha256,
        })
    else
        failed = failed + 1
        shellglow.log.error(name .. ": " .. result.error.message, { host = name })
        report:add({ host = name, status = "failed: " .. result.error.code })
    end
end
report:show()
return { versions = versions, failed = failed, rows = report:rows() }
