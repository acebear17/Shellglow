-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.start.format-data
-- @name Format data
-- @description Turns one made-up list into JSON, CSV and a table. Needs no permission and reaches nothing.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @tags start data
-- @readonly
--
-- The data is made up here, so the script can be run as it is. In a real script it would come from a command
-- or a file.

local services = {
    { name = "nginx", state = "active", restarts = 0, memory_mb = 48.5 },
    { name = "postgresql", state = "active", restarts = 1, memory_mb = 912.25 },
    { name = "backup.timer", state = "failed", restarts = 4, memory_mb = 0 },
}

-- JSON, as another program would read it.
shellglow.log.info("As JSON:")
print(shellglow.json.encode(services, { pretty = true }))

-- CSV, with the columns in an order of our choosing.
shellglow.log.info("As CSV:")
print(shellglow.csv.encode(services, { columns = { "name", "state", "restarts", "memory_mb" } }))

-- Columns of equal width, for reading in the output.
shellglow.log.info("As text:")
for _, s in ipairs(services) do
    print(shellglow.str.pad(s.name, 16) .. shellglow.str.pad(s.state, 8) .. string.format("%7.1f MiB", s.memory_mb))
end

-- A table, which the output shows with its title.
local report = shellglow.report.new({ title = "Services", columns = { "name", "state", "restarts", "memory_mb" } })
for _, s in ipairs(services) do
    report:add(s)
end
report:show()

return { services = #services }
