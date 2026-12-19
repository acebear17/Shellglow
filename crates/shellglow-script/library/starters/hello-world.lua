-- SPDX-License-Identifier: GPL-3.0-only
-- @id shellglow.start.hello-world
-- @name Hello, world
-- @description The smallest script: writes two lines to the output and returns a value. Needs no permission and reaches nothing.
-- @author Shellglow
-- @version 1.0.0
-- @api 1
-- @tags start
-- @readonly
--
-- Press Run. What a script writes appears under Output, and what it returns is shown when it ends.

shellglow.log.info("Hello from " .. shellglow.script.name)
print("print() writes to the output too")

return { greeting = "hello", api = shellglow.api_version }
