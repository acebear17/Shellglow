-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.start.parameters
-- @name Parameters
-- @description Shows how a script asks for values before it runs: text, a number, yes or no, one of a list, and a length of time. Needs no permission and reaches nothing.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @tags start parameters
-- @readonly
-- @parameter service string "nginx" label="Service" description="The name to show in the report." required
-- @parameter threshold integer 80 min=1 max=100 label="Warn from (%)"
-- @parameter verbose boolean false label="Explain each step"
-- @parameter format choice text options=text|json label="Show as"
-- @parameter window duration 15m label="Look back"
--
-- Each `@parameter` line is a field Shellglow asks for when you press Run. A value that doesn't fit its type
-- or range is refused before anything runs. Parameters can't hold passwords: a host's login stays with the
-- host.

local p = shellglow.params

if p.verbose then
    shellglow.log.debug("Values arrive in shellglow.params, already of the right type.")
    shellglow.log.debug("A duration is in whole seconds: " .. tostring(p.window))
end

-- Made-up measurements, so the script can be run as it is.
local samples = { 42, 67, 91, 58, 83 }
local over = 0
for _, value in ipairs(samples) do
    if value >= p.threshold then over = over + 1 end
end

local result = {
    service = p.service,
    threshold = p.threshold,
    window_minutes = p.window // 60,
    samples = #samples,
    over_threshold = over,
}

if p.format == "json" then
    print(shellglow.json.encode(result, { pretty = true }))
else
    shellglow.log.info(string.format(
        "%s: %d of %d samples in the last %d minutes were at or over %d%%",
        result.service, over, #samples, result.window_minutes, p.threshold
    ))
end

return result
