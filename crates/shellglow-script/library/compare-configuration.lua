-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.compare-configuration
-- @name Compare a configuration file
-- @description Compares one text file across the selected hosts with the copy on the first. Says how many lines differ and where, never what they hold.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission files.remote.read
-- @protocol ssh
-- @tags configuration compare
-- @readonly
-- @parameter path string /etc/ssh/sshd_config label="File on the hosts"
-- @parameter ignore_comments boolean true label="Ignore comments and empty lines"
--
-- Changes nothing on the servers.

local hosts = shellglow.hosts.selected() or {}
if #hosts < 2 then
    shellglow.error("invalid_argument", "Select at least two hosts to compare.")
end
local path = shellglow.params.path
local report = shellglow.report.new({
    title = "Compared " .. path,
    columns = { "host", "status", "lines", "only_here", "missing_here", "first_difference" },
})

-- The lines that count, each with its number in the file.
local function significant(text)
    local lines = {}
    for number, line in ipairs(shellglow.str.lines(text)) do
        line = shellglow.str.rtrim(line)
        local skip = shellglow.params.ignore_comments and (line == "" or line:match("^%s*[#;]"))
        if not skip then
            lines[#lines + 1] = { number = number, text = line }
        end
    end
    return lines
end

local results = shellglow.parallel(hosts, { concurrency = 5, timeout = 60 }, function(host)
    local session, err = shellglow.sessions.connect(host, { timeout = 15 })
    if not session then
        shellglow.error(err.code, err.message)
    end
    local text, problem = session:files():read_text(path, { max = 1024 * 1024 })
    session:disconnect()
    if not text then
        shellglow.error(problem.code, problem.message)
    end
    return { lines = significant(text) }
end)

-- How often each line occurs, so that a repeated line counts as often as it is there.
local function counted(lines)
    local count = {}
    for _, line in ipairs(lines) do
        count[line.text] = (count[line.text] or 0) + 1
    end
    return count
end

-- Lines of `a` that `b` doesn't have.
local function missing(a, b)
    local left, number = counted(b), 0
    for _, line in ipairs(a) do
        if (left[line.text] or 0) > 0 then
            left[line.text] = left[line.text] - 1
        else
            number = number + 1
        end
    end
    return number
end

local base, base_name, failed, different = nil, nil, 0, 0
for i, result in ipairs(results) do
    local name = hosts[i].name
    if not result.lines then
        failed = failed + 1
        shellglow.log.error(name .. ": " .. result.error.message, { host = name })
        report:add({ host = name, status = "failed: " .. result.error.code })
    elseif not base then
        base, base_name = result.lines, name
        report:add({ host = name, status = "compared with", lines = #base })
    else
        local first
        for n = 1, math.max(#base, #result.lines) do
            local here, there = result.lines[n], base[n]
            if not here or not there or here.text ~= there.text then
                -- The line in this host's file; past its end, the line in the other one.
                first = here and here.number or there.number
                break
            end
        end
        different = different + (first and 1 or 0)
        report:add({
            host = name,
            status = first and "different" or "same",
            lines = #result.lines,
            only_here = missing(result.lines, base),
            missing_here = missing(base, result.lines),
            first_difference = first,
        })
    end
end
report:show()
return { compared_with = base_name, different = different, failed = failed, rows = report:rows() }
