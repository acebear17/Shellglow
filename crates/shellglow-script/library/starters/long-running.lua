-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.start.long-running
-- @name Long-running work
-- @description Counts for a while and shows its progress, so you can try Stop. Needs no permission and reaches nothing.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @tags start progress
-- @readonly
-- @parameter steps integer 20 min=1 max=120 label="Steps"
-- @parameter pause number 0.5 min=0.1 max=5 label="Seconds for each step"
--
-- Press Run, then Stop. A stop can't be caught: the script ends where it is, whatever `pcall` is around it,
-- and the output says that it was stopped. What a server had already done would stay done.

local steps, pause = shellglow.params.steps, shellglow.params.pause
local timer = shellglow.timer()

for step = 1, steps do
    shellglow.progress(step, steps, "Step " .. step .. " of " .. steps)
    shellglow.log.info(string.format("step %d of %d", step, steps))
    -- Waiting ends at once when the run is stopped.
    local ok = pcall(shellglow.sleep, pause)
    if not ok then
        -- Never reached after a stop: the script has ended by then.
        shellglow.log.error("the wait failed")
    end
end

shellglow.log.info(string.format("finished in %.1f seconds", timer:elapsed()))
return { steps = steps }
