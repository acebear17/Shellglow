<!-- SPDX-License-Identifier: GPL-3.0-only -->
# The metadata header

Comment lines at the top of a script, before any code, written as `-- @key value`. The header ends at the first line that isn't a comment.

```lua
-- @id acme.restart-check
-- @name Restart check
-- @description Lists hosts that need a restart.
-- @author Acme operations
-- @version 1.2.0
-- @api 1
-- @permission sessions.connect, sessions.execute
-- @optional_permission reports.export
-- @protocol ssh
-- @tags linux maintenance
-- @parameter days integer 30 min=1 max=365 label="Warn after (days)"
-- @parameter format choice csv options=csv|json label="Format"
-- @readonly
```

| Key | Meaning |
|---|---|
| `@id` | Stays the same between versions, so an import finds the script it replaces. Letters, digits, `-`, `_` and `.`. |
| `@name`, `@description`, `@author` | For people. `@description` may be repeated. |
| `@version` | Like `1.0.0`. |
| `@api` | The API version it was written for. Now `1`. |
| `@shellglow` | The oldest Shellglow it runs on. |
| `@permission` | What it needs. Without it, the script doesn't run. |
| `@optional_permission` | What it can do without. The person may leave it out; the call then returns `permission.denied`. |
| `@protocol` | The only protocols it works with. |
| `@tags` | For searching. |
| `@parameter` | See below. |
| `@example` | How to use it. |
| `@readonly` | States that it changes nothing on servers. Information only: nothing enforces it, and `sessions.execute` can still run any command. |

A header **asks**. It never grants anything, and a call whose permission isn't in the header is refused even if the person would allow it. An unknown key is a warning.

## Parameters

`-- @parameter name type default setting=value ...`

Text with spaces goes in double quotes. The values are in `shellglow.params`.

| Type | Value in Lua |
|---|---|
| `string` | text |
| `integer`, `number` | number, with `min=` and `max=` |
| `boolean` | `true` or `false` |
| `choice` | one of `options=a\|b\|c` |
| `multi` | a list from `options=` |
| `host`, `group` | a host's or group's id. Its hosts become part of what is approved. |
| `file`, `directory` | an absolute path. It has to be in an approved folder. |
| `duration` | seconds, written as `90`, `15m` or `2h` |

Settings: `label=`, `description=`, `options=`, `min=`, `max=`, `default=` and the word `required`.

Parameters can't hold secrets. A type or name such as `password`, `token` or `secret` is an error, and so is a value that looks like a private key or an access token. Save the login with the host instead.

## Signatures

A signature is a small JSON file beside the script, `health.lua.sig`:

```json
{ "algorithm": "ed25519", "key": "<public key, Base64>", "signature": "<signature, Base64>" }
```

It is an Ed25519 signature (RFC 8032) over the script's exact bytes, so any tool that makes one will do. `shellglow_script::signing::sign` is there for release scripts. It counts when the key is listed in the `scripts.trusted_signers` policy, and it says who vouches for the script; it grants no permission. With `scripts.require_signed`, scripts and modules without such a signature don't run. The scripts that come with Shellglow are part of the program and need none. Editing a script removes its signature.
