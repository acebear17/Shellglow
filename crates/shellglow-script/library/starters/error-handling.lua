-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.start.error-handling
-- @name Handling errors
-- @description The three ways a script meets an error: a value that comes back with one, an error that is caught, and an error that ends the script. Needs no permission and reaches nothing.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @tags start errors
-- @readonly
-- @parameter fail boolean false label="End with an error" description="Shows what a failed run looks like, with the line it failed on."

-- 1. A call that can fail for an ordinary reason returns nil and an error. Nothing is raised.
local value, err = shellglow.json.decode("{ not json")
if not value then
    shellglow.log.warn("json.decode returned an error: " .. err.code .. " (" .. err.message .. ")")
end

-- 2. Wrong use raises. `pcall` catches it, and `errors.of` gives the same code and message.
local ok, caught = pcall(function()
    return shellglow.time.format(0, "%Q")
end)
if not ok then
    local e = shellglow.errors.of(caught)
    shellglow.log.warn("time.format raised and was caught: " .. e.code)
end

-- 3. A script's own error, with a code other scripts and people can rely on.
local function check(percent)
    if percent > 90 then
        shellglow.error("disk.full", "the disk is " .. percent .. "% full")
    end
    return percent
end

local fine, problem = pcall(check, 97)
if not fine then
    local e = shellglow.errors.of(problem)
    shellglow.log.info("check failed as expected: " .. e.code .. ": " .. e.message)
end

if shellglow.params.fail then
    -- Not caught: the run ends as failed, and the output names this line.
    check(99)
end

shellglow.log.info("Finished without an error.")
return { handled = 3 }
