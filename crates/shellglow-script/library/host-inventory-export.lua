-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.host-inventory-export
-- @name Export the host inventory
-- @description Saves the list of saved hosts to a file on this computer. Connects to nothing, and holds no login details.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @permission hosts.read
-- @permission reports.export
-- @tags inventory report export
-- @readonly
-- @parameter format choice csv options=csv|json|markdown|html label="Format"
-- @parameter group string "" label="Only this group"
-- @parameter path string "" label="Save as" description="A full path. Left empty, a dialog asks."
--
-- Changes nothing on the servers.

local params = shellglow.params
local hosts, err
if params.group ~= "" then
    hosts, err = shellglow.hosts.find({ group = params.group })
else
    hosts, err = shellglow.hosts.list()
end
if not hosts then
    shellglow.error(err.code, err.message)
end
if #hosts == 0 then
    shellglow.error("no_hosts", "There are no hosts to export.")
end
table.sort(hosts, function(a, b) return a.name < b.name end)

local report = shellglow.report.new({
    title = "Hosts",
    columns = { "name", "address", "protocol", "groups", "tags", "os" },
})
for _, host in ipairs(hosts) do
    report:add({
        name = host.name,
        address = host.address,
        protocol = host.protocol,
        groups = table.concat(host.groups, " / "),
        tags = table.concat(host.tags, ", "),
        os = host.os,
    })
end
report:show()

local path = params.path ~= "" and params.path or nil
local saved, problem = report["export_" .. params.format](report, path)
if not saved then
    shellglow.error(problem.code, problem.message)
end
shellglow.log.info("Saved " .. #hosts .. " hosts to " .. saved)
return { hosts = #hosts, path = saved }
