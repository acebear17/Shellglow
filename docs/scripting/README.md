<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Writing scripts

Shellglow runs Lua 5.4 scripts on your computer. A script can connect to your saved hosts, run commands, move files and make reports. Nothing has to be installed on the servers, and no online service is involved.

- [Metadata header](metadata.md): name, permissions and parameters
- [API reference](api.md)
- [Integration guide](integration.md), for people working on Shellglow itself
- Examples: 20 read-only scripts in `crates/shellglow-script/library/`, and 7 getting-started scripts in `library/starters/` that reach nothing. Both are on the **Scripts** page

In Shellglow: open **Scripts** in the bar on the left, press **New script**, write, and press **Run script** (F5). The help that comes with Shellglow has a chapter on it.

## A first script

```lua
-- @name Kernel versions
-- @version 1.0.0
-- @api 1
-- @permission sessions.connect
-- @permission sessions.execute
-- @readonly

for _, host in ipairs(shellglow.hosts.selected() or {}) do
    local session, err = shellglow.sessions.connect(host, { timeout = 15 })
    if not session then
        shellglow.log.error(host.name .. ": " .. err.message)
    else
        local out, failed = session:execute("uname -r", { timeout = 10 })
        if out then
            shellglow.log.info(host.name .. ": " .. shellglow.str.trim(out.stdout))
        else
            shellglow.log.error(host.name .. ": " .. failed.message)
        end
        session:disconnect()
    end
end
```

## How it behaves

**Errors.** A call that can fail for an ordinary reason returns `nil, err`, where `err` has a stable `code` and a `message`. A command that ends with an error is still a result: look at `exit_code`. Wrong use of a function raises, and `pcall` gives the same kind of `err`.

**Stops can't be caught.** When a person cancels, or a limit is reached, the script ends, whatever `pcall` surrounds it. A command a server has already run isn't undone.

**Permissions are asked for, not taken.** The header names what the script needs. Before it runs, Shellglow shows that with the hosts and folders it covers, and a person decides. They can allow it once, or allow this exact text for good. Changing the script, a module, the hosts, the folders or the organisation's policy asks again.

**Sessions are the script's own.** `sessions.connect` opens a new connection and closes it at the end of the script. To use a terminal that is open, the person has to choose it for the run; a script never closes it, and can't read or type while it asks for a password.

**Signing in.** Shellglow signs in with the host's saved login. A script never sees a password or a key, and parameters can't hold one. If Shellglow has to ask something first, such as whether to trust a new server, a person answers, never the script.

**Many hosts at once.** `shellglow.parallel` runs a function for each item, several at a time, and keeps going when one fails. The functions take turns: no two run Lua at the same moment, so they can share variables.

**Modules.** `require("acme.net")` loads `acme/net.lua` from the library's `modules` folder and nothing else. A module is part of what a person approves.

**What Lua lacks here.** There is no `io`, `package`, `debug`, `load`, `dofile` or native module. `os` only has `time`, `clock` and `date`. Lua patterns refuse text longer than 1 MiB; `shellglow.re` takes any length in linear time.

## Limits

| What | Usually | Policy key |
|---|---|---|
| Time | 10 minutes | `scripts.max_duration_secs` |
| Memory | 64 MiB | `scripts.max_memory_mb` |
| Operations at once | 8 | `scripts.max_concurrency` |
| Hosts in one run | 100 | `scripts.max_targets` |
| Log output | 1 MiB | `scripts.max_output_kb` |
| One command's output | 1 MiB, then cut (`truncated`) | |
| One file | 16 MiB | |
| File operations | 10 000 | |
| Calls into Shellglow | 100 000 | |
| Lua instructions | 2 000 million | |

Policy can lower these, never raise them. Time, memory, hosts and log output are also on the **Scripts** page of Settings.

## Completion in other editors

`crates/shellglow-script/types/shellglow.lua` describes the API for the Lua language server. Add its folder to `Lua.workspace.library`.
