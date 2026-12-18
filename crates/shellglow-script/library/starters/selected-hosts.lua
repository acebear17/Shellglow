-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.start.selected-hosts
-- @name Selected hosts
-- @description Shows what a script can see of the hosts chosen for this run. It connects to nothing, and no login is ever part of it.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @tags start hosts
-- @readonly
--
-- Choose one or more hosts when you press Run. A script only ever gets the hosts chosen for that run.

local hosts = shellglow.hosts.selected() or {}
if #hosts == 0 then
    shellglow.log.warn("No host was chosen for this run. Run it again and pick one.")
    return { hosts = 0 }
end

local report = shellglow.report.new({
    title = "Chosen for this run",
    columns = { "name", "address", "protocol", "groups", "tags", "terminal open" },
})
for _, host in ipairs(hosts) do
    report:add({
        name = host.name,
        address = host.address,
        protocol = host.protocol,
        groups = table.concat(host.groups, " / "),
        tags = table.concat(host.tags, ", "),
        ["terminal open"] = host.connected and "yes" or "no",
    })
end
report:show()

return { hosts = #hosts }
