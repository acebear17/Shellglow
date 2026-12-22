<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0032 — In-terminal AI assist ("Assist")

- **Status:** Accepted (2026-12-08); amended 2026-12-09 (shown as "AI Assist"; the robot button is the
  per-host opt-in, §6), 2026-12-13 (the robot button checks the AI app before it goes on, §6; Claude Code runs
  without the person's hooks and plugins, §2; it is asked for both in one request, after a shorter pause, §2, §7;
  an option forces quick answers, §6) and 2026-12-22 (a row is kept free for remarks, §5)
- **Date:** 2026-12-08
- **Amends:** ADR 0003 MCP #1 ("no MCP client for now"): see "Reversal of ADR 0003 #1" below.
  Inline suggestions only; chat and text-to-command are not part of it.
- **Relates to:** ADR 0001 #5, #6; ADR 0003 #3, #4; ADR 0004 #1, #3, M1–M3; ADR 0006 P3, P4, P5; ADR 0008 #2, #4;
  ADR 0011; ADR 0013; ADR 0021 R3, R5; ADR 0029 (system detection); `docs/design-principles.md`.

## Context
The maintainer asked for an assistant inside the terminal: lighter **ghost text** after the cursor that completes the
command being typed, and **inline remarks** (`//WARNING: …`) on a virtual line under the input line, switched on
with a robot button in the toolbar. Today Shellglow only *serves* AI programs (MCP, ADR 0003); it never calls a
model itself. This ADR decides how it may, without breaking the secret rules (ADR 0006 P4), the MCP safety model
(ADR 0003 #4), the shells' own completion, or the performance budgets (ADR 0004 #1, ADR 0008 #4).

Nothing here is implemented. Phase 2 starts only once this ADR is `Accepted`.

## Decision

### 1. Suggest-only, by construction
- Assist **never sends keys, runs commands, opens or closes sessions, or touches files**. Its only outputs are two
  pieces of display state per terminal: a ghost suggestion and a remark. The only thing that ever reaches the PTY
  is text the person accepts with their own key press (§5), and accepting never presses Enter.
- The AI apps it talks to are started with **their tools off** (§3), and any tool call they still announce aborts
  the request and discards its answer.
- Anything agentic stays with MCP and its permission model (ADR 0003 #4, ADR 0004 #2, ADR 0021 R2/R3). Assist
  is not an MCP client and adds no MCP tool.
- The AI kill switch (ADR 0004 #2) also stops Assist: in-flight requests are cancelled, the provider process is
  ended, and Assist stays off until turned on again.

### 2. The `AssistProvider` seam
A new deep module **`Assist`** in `shellglow-core` owns all behaviour (when to ask, what to send, what to show,
what to accept). Behind it, a seam with real adapters (ADR 0001 #5: a seam exists where two real adapters exist):

| Adapter | Talks to | Route |
|---|---|---|
| `claude_code` | Claude Code, installed and signed in by the person | one long-lived `claude -p` process with stream-JSON in and out |
| `codex` | OpenAI Codex CLI, installed and signed in by the person | `codex exec` per request (Stable) |
| `gemini` | Gemini CLI, installed and signed in by the person | `gemini -p` per request |
| `ollama` | Ollama's local HTTP API at `127.0.0.1:11434`, models stored locally | HTTP streaming; Ollama keeps the model loaded |
| `ollama_cloud` | the same Ollama API, for a model whose `/api/tags` entry has `remote_host` (runs on ollama.com) | as `ollama`, but treated as leaving the machine |
| `fake` | tests | scripted answers, delays and failures |

The seam, in outline (names indicative, settled in Phase 2):

- `detect() -> Presence { installed, version, signed_in: Option<bool> }` — never at start-up; only when Settings →
  Assist opens or the toggle is turned on. Uses documented commands only (`claude -v`, `claude auth status` exit
  code; `codex --version`, `codex login status` exit code; `gemini -v`; Ollama `GET /api/version`). Shellglow reads
  exit codes and version strings, never the apps' credentials or files.
- **Finding an app** (amended): presence is decided by finding the program, never by whether a command ran. One
  search in core (`find_program`), shared with AI access's list of programs and with how the app is then started:
  the PATH (on Windows `.exe`, `.cmd`, `.bat`, folder by folder, never beside Shellglow nor in a relative folder),
  then where a person's own installs go (npm's `%APPDATA%\npm` / `~/.npm-global/bin`, `~/.local/bin`,
  `%LOCALAPPDATA%\Programs\<app>`, `/usr/local/bin`, pnpm, Volta, nvm…), then inside a Microsoft Store app that
  carries the program (the Codex app's `app\resources\codex.exe`, found through the package folder Windows records
  for the person, newest version first). A desktop session's PATH often lacks these. Sign-in is reported apart: an
  app found whose sign-in check fails, or can't run, is "found, but not signed in" with the command to run
  (`codex login`, `claude auth login`), never "not found".
- `models() -> ModelList` — `Listed(Vec<Model>)` where the app documents a list, `FreeText { presets }` where it
  doesn't.
- `efforts(model) -> Option<Vec<Effort>>` — `None` hides the effort control.
- `complete(request) -> stream of text` and `remark(request) -> stream of text`, both cancellable.
- `test(model, effort)` — one tiny call used to validate a free-text model and the effort.

**Credentials are never Shellglow's** (same stance as ADR 0006 P3/P5): it doesn't sign in, store keys, read token
files or pass API keys. If an app isn't installed or isn't signed in, Settings → Assist says so and links the app's
own setup page. Claude Code's `--bare` mode is **not** used, because it ignores the person's subscription sign-in
and needs an API key in the environment.

How each app is called, as checked in its official documentation on 2026-12-08:

| | Claude Code | Codex CLI | Gemini CLI | Ollama |
|---|---|---|---|---|
| Non-interactive call | `claude -p` | `codex exec` (alias `codex e`), Stable | `gemini -p` / `--prompt` (headless) | `POST /api/generate` |
| Choose a model | `--model <alias or full name>`; aliases `default`, `sonnet`, `opus`, `haiku`, `fable`, `best` | `--model` / `-m` | `--model` / `-m`; aliases `auto`, `pro`, `flash`, `flash-lite` | `model` field |
| Reasoning effort | `--effort low\|medium\|high\|xhigh\|max` (levels depend on the model; an unsupported level falls back to the highest supported one below it) | `-c model_reasoning_effort="<level>"` (levels such as `low`…`xhigh`, `max`, `ultra`, depend on model and client) | **No flag.** Only `thinkingConfig` inside `modelConfigs` aliases in `settings.json` | `think`: `true`/`false` or a named level; the model's own values come from `POST /api/show` → `thinking.values` |
| List models | **Not documented** for non-interactive use (`/model` picker is interactive) | Only through `codex app-server` `model/list` (returns models with `supportedReasoningEfforts`) or `codex debug models`; **both Experimental** | **Not documented** (`/model` dialog is interactive) | `GET /api/tags` |
| Long-lived / streaming | `--input-format stream-json --output-format stream-json --verbose` keeps one process taking messages on stdin; `--include-partial-messages` streams tokens | `codex app-server` (JSON-RPC over stdio, `thread/start`, `turn/start` with `effort`, `turn/interrupt`) — **Experimental**; `exec --json` streams JSONL events per run | `--output-format stream-json` streams events per run; ACP mode (`--experimental-acp`, `--acp`) is **experimental** | `"stream": true` (default) streams NDJSON; `keep_alive` keeps the model loaded between requests |

Resulting routes and settings UI:

- **Claude Code:** one process per provider, not per tab, started on first need:
  `claude -p --input-format stream-json --output-format stream-json --verbose --model <m> [--effort <e>]
  --tools "" --disallowedTools "mcp__*" --strict-mcp-config --setting-sources user --no-session-persistence
  --max-turns 1 --system-prompt <fixed Shellglow text>`, working directory an empty folder Shellglow owns. Each
  request is one user message on stdin. Because the conversation grows with each message, the process is
  **recycled** after a fixed number of requests (start: 20) and on any model/effort change. Cancelling a request
  discards its answer; the stdin "interrupt" control is documented only through the Agent SDK, not as a CLI wire
  protocol, so it is **not used**. If the process misbehaves, it is ended and Assist falls back to one `claude -p`
  per request with the same flags. Model: free text with the documented aliases as presets (e.g. `sonnet` +
  `medium` gives the maintainer's example, Sonnet 5.5 at medium effort; Sonnet 5.5's default effort is medium),
  validated with a test call. Effort control shown.
  **Amended 2026-12-13:** it is started with `CLAUDE_CODE_SAFE_MODE=1` in its environment (what `--safe-mode`
  sets), so the person's hooks, plugins, skills and CLAUDE.md stay out. They held every
  answer back: measured with Haiku at high effort and three plugins on, a first answer took 10 to 13 s and later ones
  3 to 9 s; without them, 2 to 4 s and mostly about 1 s. Hooks could also read the request's text. Sign-in, the
  `env` of the person's settings (a proxy) and the organisation's managed settings still apply. The variable is
  used rather than the flag because a Claude Code too old to know it ignores it, where an unknown flag would stop
  it from starting.
  **Amended 2026-12-13 (owner), to answer within about a second:**
  - **One request for both.** With suggestions and remarks both on, Claude Code gets one request a line and answers
    in two lines, the suggestion then the remark (`assist.both` in the record). A command that failed still gets a
    request for its remark alone. Other apps are asked as before.
  - **Started early.** It starts, with nothing sent, when the person first types on a host Assist is on for, and its
    replacement as soon as 20 requests are used up, not at the next request.
  - **The stdin interrupt is now used**, for a request typed over, so the next one doesn't wait for an answer nobody
    wants (measured: about 0.9 s instead of 1.5 s). It isn't documented for the CLI, so nothing depends on it: a
    Claude Code that ignores it finishes the answer, which is read past as before. It isn't sent before the process
    has answered once: a conversation that held only a broken-off request made Haiku think for up to 5 s.
  - Measured with Haiku at medium effort, 20 lines: a median of 0.9 s, 0.8 to 2.3 s (the model thinks first on some
    lines), after a pause of 150 ms.
- **Codex:** `codex exec --json --ephemeral --skip-git-repo-check --sandbox read-only -C <empty folder>
  -m <m> -c model_reasoning_effort="<e>" -c features.shell_tool=false -c web_search="disabled"
  --ignore-user-config -c mcp_servers={} -` with the prompt
  on stdin. One process per request, so Codex gets a longer debounce (§7). Model: free text, validated with a test
  call (the list is only available from Experimental commands). Effort control shown, validated by the same call.
  `--ignore-user-config` keeps the person's `$CODEX_HOME/config.toml` (and the MCP servers it names) out of the
  run; `mcp_servers={}` empties the table in case an override is merged rather than replaced. A Codex too old to
  know the flag refuses to start, so Assist fails closed rather than running with the person's servers. The flag
  was checked against `codex exec`'s own definition on 2026-12-09 (`codex-rs/exec/src/cli.rs`: "Do not load
  `$CODEX_HOME/config.toml`; auth still uses `CODEX_HOME`", a global `exec` option), so it is kept alongside the
  `-c` overrides.
- **Gemini CLI:** `gemini -e none --allowed-mcp-server-names shellglow-no-server -p "<fixed instruction>" -m <m>
  -o stream-json`, context on stdin (the docs say `-p` is appended to stdin input), working directory an empty
  folder Shellglow owns, default approval mode (never `yolo` or `auto_edit`). Tools are off in layers: `-e none`
  loads no extensions; the MCP allowlist names a server that doesn't exist, so none of the person's servers
  start; and Shellglow writes `.gemini/settings.json` in its own folder with `tools.core` set to one tool name
  that doesn't exist (an allowlist, which replaces rather than merges) and `tools.exclude` listing the built-in
  tools (merged as a union), plus `mcp.allowed` with the same unmatched name. The same file is also named as
  Gemini's **system settings file** with `GEMINI_CLI_SYSTEM_SETTINGS_PATH` (verified in Gemini CLI's
  configuration reference, 2026-12-09): system settings are read whether or not the folder is trusted and take
  precedence over every other settings file, so the person's own settings can't turn a tool or server back on.
  The workspace copy stays (workspace settings are ignored in an untrusted folder, and headless Gemini refuses to
  run in one at all). A `tool_use` event still ends the request. One process per request. Model: free text with the documented aliases as presets,
  validated with a test call. **No effort control**: the only route is editing the person's `settings.json`, which
  Shellglow won't do.
- **Ollama:** HTTP to `127.0.0.1:11434` only (Ollama's default bind) with `stream: true`, `keep_alive`, a small
  `num_predict`; cancelling closes the connection. Model list from `/api/tags`; effort shown only when
  `/api/show` reports `thinking.values` other than `[false]`, offering exactly those values. A model with
  `remote_host` is listed as "runs on ollama.com" under provider `ollama_cloud`.

No new dependency: processes run through core's existing command runner on Tokio; the Ollama adapter reuses core's
own HTTP code (as the updater's `update::web`). If that can't stream NDJSON cleanly, the new dependency gets its own
ADR first.

### 3. What leaves the machine, and what never does
**Assist reads the screen, not the keyboard.** It takes the input line from the terminal grid (what the shell
echoed), never from the stream of keys typed. Input the shell doesn't echo is therefore never in its hands.

May be sent, per request, only for an opted-in host while Assist is on:
- the current input line (text after the prompt, up to the cursor);
- the host's system or shell type as already detected (ADR 0029: `linux`, `windows`, a network device…; the local
  shell's name: PowerShell, Command Prompt, Git Bash…);
- the current directory, when the shell reports it (OSC 7) or the prompt shows it, with the home folder written as
  `~`;
- the last N lines of output above the prompt (`ai_assist.context_lines`, default **10**);
- for remarks after a failure: the exit code, when OSC 133;D reports one.

Before anything is sent, every piece passes, in order: `redact::plain` (escape codes and invisible characters
out), `redact::redact` (every pattern the existing redactor knows: keys, tokens, `password=…`, URLs with
passwords, shadow hashes, cluster secrets…), and the `Scrub` of currently unlocked secret values (ADR 0006 P4).
The saved host's name, address and user name are replaced with placeholders (`<host>`, `<address>`, `<user>`),
including in prompt lines. A request that still contains `[redacted]` is sent with the placeholder in place: the
model never sees the value.

Never sent:
- input typed while echo is off (§4 suppression; and it is never on screen to be read);
- anything the redactor or the secret scrub hides;
- any secret from the vault or a secret provider, or any secret reference;
- the host's saved name, address, port, user, key paths or jump hosts;
- scrollback beyond N lines, other tabs, files, clipboard, environment variables;
- anything at all for a host that isn't opted in, or while policy or the kill switch has Assist off.

Where it goes: to the AI app the person chose, running as the person on this computer, and from there to that
vendor's service under the person's own account and terms (Anthropic, OpenAI, Google), or to a local Ollama model,
in which case it stays on the computer (`ollama_cloud` models leave it). The settings page states which, next to
the provider. Requests are put on the apps' **stdin, never their command line**, since other local users can read
command lines in the process list; the command line carries only Shellglow's fixed instruction text and flags.

Server output is untrusted text inside the prompt (it can say "ignore your instructions"). With tools off and
suggest-only, the worst it can do is a misleading suggestion or remark, which the person sees before accepting and
which never runs by itself.

### 4. Ghost text, and keeping clear of the shell's own completion
**With no suggestion visible, every key goes to the PTY unchanged, Tab included.** Assist intercepts a key only
while its suggestion is on screen, and only the accept, accept-word and (for remarks) dismiss keys.

**Default keys** (both configurable: `ai_assist.accept_key`, `ai_assist.accept_word_key`):

| Action | Default | Taken only when |
|---|---|---|
| Accept the whole suggestion | **Right Arrow** | a ghost suggestion is visible (which implies the cursor is at the end of the input) |
| Accept the next word | **Ctrl+Right Arrow** | same |
| Dismiss a remark | **Esc** (`ai_assist.dismiss_key`, may be set to none) | a remark is visible |

Reasoning, shell by shell:
- **Tab is never used.** It is the completion key in bash, zsh, fish, PowerShell/PSReadLine, Command Prompt and
  network-device CLIs (Cisco IOS, Junos and similar also use `?` for help and, on Junos, Space).
- **Ctrl+Space is not used:** PSReadLine binds it to `MenuComplete` (Windows and Emacs modes) and zsh/bash to
  set-mark; zsh-autosuggestions' own docs suggest it as an accept key.
- **Right Arrow at the end of the input** moves nothing in bash/readline, zsh, PowerShell or network-device CLIs: the
  cursor is already at the end. It is the key people already use to accept an inline suggestion (fish
  autosuggestions, zsh-autosuggestions, PSReadLine's inline predictions), so it carries no new habit. Those shells'
  *own* suggestions are never shown together with Assist's (suppression below), so the two never compete for it.
  One known loss: in Command Prompt, Right Arrow at the end of the line copies the next character of the previous
  command (like F1); while an Assist suggestion is visible Shellglow takes it, and F1 still does it.
- **Ctrl+Right Arrow** is word movement in PSReadLine (`NextWord`, Windows mode) and, through distributions'
  `inputrc`, in bash; at the end of the input it moves nothing. fish uses Ctrl+Right to accept one token of its
  own autosuggestion, so the meaning matches.
- **Esc for remarks** closes the remark **and still reaches the shell**, so vi-mode users and Emacs-mode readline
  users (Esc as Meta) lose nothing. Only when the dismiss key is set to something other than Esc is that key taken.
  Remarks also vanish on any line change, and the key can be changed or set to none (click and line change still
  dismiss).
- Any other key **dismisses the ghost at once and goes to the PTY as normal**; no key is ever swallowed apart from
  the ones above while their overlay is visible.

**Accepting** sends exactly the visible suggestion text and nothing else:
- the text is cleaned first: one line, no C0/C1 control characters, no ESC, no DEL, no Tab, and at most 256
  characters, so accepting can never press Enter, start an escape sequence or trigger completion;
- if the terminal has bracketed paste on (DECSET 2004), it is sent as a bracketed paste, so a shell in vi command
  mode inserts it instead of reading it as commands; otherwise as typed characters;
- on a host detected as a network device, the suggestion is cut before any `?`, which those CLIs act on as help.

**Nothing to offer shows nothing.** The completion instruction tells the app to reply with only the characters
that follow the typed text, or with exactly `NO_SUGGESTION` when it has nothing to add, is unsure, or the typed
text has a mistake (the remark says so instead). A fixed word is used because the apps don't reliably send an empty
reply; it is plain ASCII without shell characters, as the instruction must be. Core then checks the reply before
anything shows (`assist::completion`), and shows nothing when it:
- contains `NO_SUGGESTION` (any case);
- starts with a label, the model's own or echoed from its instruction (`ask:`, `complete:`, `suggestion:`,
  `answer:`, `task:`, `remark:`…), checked against a fixed list so `Content-Type: x` and the like still pass;
- reads as prose: more than 80 cells, a sentence break (`.`, `?` or `!`, a space, a capital letter), words of the
  instruction (`typed text`, `characters that`, `shell command`), or a quoted sentence (wrapped whole in quotes and
  ending in `.`, `?` or `!`).

One pair of backticks around the whole reply is a code span and is taken off; only the first line counts, as
before. A reply that is refused replaces whatever was shown: nothing from an earlier request stays.

**A line the remark calls a mistake gets no suggestion.** When an `//ERROR:` remark arrives for the line shown,
its suggestion goes; a suggestion that arrives while such a remark stands for the same line isn't shown.

**It fits on the row or it doesn't show.** The ghost is drawn on the cursor's row only, from the cursor cell, as one
strip; it is never drawn past the terminal's last column. A suggestion whose width (wide characters count two
cells) doesn't fit in the columns left on the row is not shown at all, rather than clipped with an ellipsis:
a clipped one would accept text the person can't see. Shells do wrap long input onto the next row, but the ghost is
a one-row overlay over a row that is checked blank to its right (§4 item 4), so a suggestion that would wrap is
left out. The fit is checked each time the view is drawn, so a terminal made narrower hides one that no longer
fits.

**Suppression.** No request is made, and any ghost or remark is hidden, while any of these holds:
1. **Not at a prompt.** Preferred: OSC 133 prompt marks (A prompt start, B input start, C command output, D
   finished). Core already reads 133;D; it learns A, B and C. Between C and the next A/B, the session is not at a
   prompt. Fallback when a shell sends no marks: output has been quiet for ≥ 150 ms, the cursor row's text before
   the input matches a known prompt end (`$ `, `# `, `% `, `> `, `❯ `, `PS …> `, a network device's `name>` /
   `name#`), and the prompt text equals the one learned at the start of the line (recorded at the first key press
   after output went quiet). If neither can tell, Assist stays silent. Shellglow injects no shell-integration
   script into remote shells.
2. **The alternate screen** is active (vim, less, top, htop, tmux panes in alternate screen…): `Terminal::alt_screen()`.
3. **Echo is off.** Local Unix PTYs: the `ECHO` flag of the terminal settings. SSH sessions and Windows ConPTY,
   where that flag can't be read: the text before the cursor ends like a secret prompt (`password`, `passphrase`,
   `passcode`, `PIN`, `token`, `OTP`, `verification code`, followed by `:`), or a printable key was sent and the
   screen showed nothing for it. The line is then off-limits until the next prompt.
4. **The shell draws its own suggestion:** any non-blank cell to the right of the cursor on the input line (or its
   wrapped continuation). This catches fish and zsh-autosuggestions (muted grey, `fg=8` by default) and PSReadLine's
   inline predictions whatever their colour, and it also keeps Assist out of mid-line edits.
5. **A completion menu or list is on screen:** any non-blank cell below the cursor row in the visible area (at a
   prompt the rows below are normally blank: zsh menu select, PSReadLine `ListView` and `MenuComplete`, bash's
   lists all draw there), and for one debounce interval after Tab.
6. The person is viewing scrollback (display offset ≠ 0), selecting text, composing with an input method, or a
   paste is in progress.
7. The host isn't opted in, Assist or the feature is off, policy forbids it, or the kill switch is on.
8. **Typing goes to several panes** (broadcast): Assist keeps quiet in every pane, clears what it shows, and
   starts again when broadcast ends. A suggestion accepted in one pane would otherwise not reach the others.

A line typed while echo was off gets no remark after it fails either: the command it ran is never read.

### 5. Rendering of overlays
- Ghost text and remarks are **overlays in `shellglow-ui`**, drawn from Assist's state. They are **never written to
  the PTY, the terminal grid, scrollback, copy/selection, session logs, or the audit log** (except as §6 allows).
  Copy reads the grid and logs read the PTY stream, so neither can see them; tests check all five (§8).
- Each overlay is its own small row strip (`Image`) drawn with the terminal's glyph cache and font, positioned over
  the terminal rows: the ghost strip starts at the cursor cell, the remark strip under the input line. The grid's
  row images are not redrawn for an overlay; showing, changing or hiding one redraws only its strip (ADR 0021 R5).
- A remark sits on the row under the input line. When the input line is the last visible row (the usual case once
  the screen has filled), the view shifts up by one row while the remark shows and back when it goes. Only the
  display moves: the PTY size and the grid are unchanged (no resize signal), and the row images are re-positioned,
  not redrawn. Remarks move with their anchor row when scrolling.
- **A row is kept free for remarks (amended 2026-12-22, owner).** The shift above moved the cursor too: when a remark
  came while the person typed on the last row, the cursor jumped to the row above, and back once the next key
  showed. Now nothing moves. While remarks are on for a terminal's host, its screen is one row shorter than there is
  room for, and a remark for a line on the screen's last row goes on the free row under it. The program is told that
  size, a full-screen one too, and gets the row back when remarks go off there: by the robot button, a setting, the
  organisation or the kill switch. A new terminal is asked for with that size at once. No row is kept with suggestions
  alone, in a view of an AI program's commands (nobody types there) or where there is room for one row only. Typing to
  several panes and handing a terminal to an AI program leave that row as it is. A program that uses the mouse is told
  a click on the free row as one on its last row.
- Colours come from `Theme`: `assist-ghost`, `assist-remark-info`, `assist-remark-warning`, `assist-remark-error`,
  each lighter than normal text, each reaching at least 3:1 against the background in every theme (high contrast
  included). Remarks start with `//` and, for warning and error, the severity word (`//WARNING:`, `//ERROR:`).
  Terminal typography stays the person's (design principles §8).
- **No motion.** Overlays appear and disappear instantly: they follow typing, which never animates (ADR 0001 #6,
  design principles §1). Reduced motion therefore needs nothing extra.
- Accessibility: the remark (and a visible suggestion, as "Suggestion: …") is the accessible description of the
  input line, so a screen reader can reach it without it being part of the terminal text.
- Remarks never block or delay Enter; Enter is not intercepted. A remark clears when the command runs or the line
  changes, and on Esc (when set) or a click.
- Suggestions and remarks are cleaned before they are shown: control characters and Unicode format characters
  (category Cf: bidirectional overrides and isolates, zero-width characters, soft hyphen, tag characters), the line
  and paragraph separators (U+2028, U+2029) and the Hangul fillers that draw as blank (U+115F, U+3164, U+FFA0) are
  removed, so an answer can't make the drawn text read differently from what accepting sends. An answer is cleaned
  before the text already typed is taken off its start, so hidden characters can't stop that text being recognised.

### 6. Policy and settings keys
All in `policy/schema.toml`, category "Assist" (the page's name in Settings), generated artefacts regenerated
(ADR 0004 M1). Policy can only tighten:

| Key | Type | Default | Tightening |
|---|---|---|---|
| `ai_assist.enabled` | bool | `false` | `only_false` (policy can force off) |
| `ai_assist.allowed_providers` | string list, values `claude_code`, `codex`, `gemini`, `ollama`, `ollama_cloud` | all | `lower` |
| `ai_assist.allowed_models` | string list of `provider:model`, `*` wildcards | `["*"]` | `lower` |
| `ai_assist.autocomplete` | bool | `true` | `only_false` |
| `ai_assist.remarks` | bool | `true` | `only_false` |
| `ai_assist.context_lines` | int, 0–200 | `10` | `lower` (policy sets the maximum) |
| `ai_assist.per_host_opt_in` | bool | `true` | `only_true` (policy can require it) |
| `ai_assist.log_content` | bool | `false` | `only_false` |

Person's settings, each with a key (AGENTS.md: every setting has one), not tightening: `ai_assist.provider`
(`none` by default), `ai_assist.model`, `ai_assist.effort`, `ai_assist.accept_key`, `ai_assist.accept_word_key`,
`ai_assist.dismiss_key`, `ai_assist.toggle_shortcut`, `ai_assist.answer_quickly`. The four key
settings are enums of a few safe choices (for example Right Arrow, End or Alt+Right Arrow; `none` where a key may be given up), not free key capture. Per-host
opt-in is stored in the database as one list of host ids under the store key `assist.hosts` (ADR 0004 #3), with
`local` for the local terminal, which counts as a host; a host removed later simply never matches. A setting that policy no longer allows (a provider or model
removed) turns Assist off with a message, never on a different provider.

**Forcing quick answers (amended 2026-12-13, owner).** `ai_assist.answer_quickly` (off by default) adds "Answer at
once, without thinking first." to every app's instruction. It can make answers much worse (Haiku then let
`sudo apt update` on FreeBSD pass in one trial), and what it saves differs from model to model, so turning it on
first shows a warning that it isn't recommended and that a lower reasoning effort should be tried first, with Cancel
and a button that acknowledges it. Turning it off asks nothing.

**The robot button is the per-host opt-in (amended 2026-12-09, owner).** The list follows the robot button: pressed
on in a tab, it adds that tab's host to `assist.hosts` (and turns `ai_assist.enabled` on if it was off); pressed
off, it removes that host only, and Assist stays on for the others (`Core::assist_press`). A host not on the list
shows the button **off**, not unavailable. A press on one host's tab is the person's explicit, per-host choice of
that host, so it satisfies `ai_assist.per_host_opt_in`, including when policy requires it (`only_true`): the list
still decides, it is only kept from the place the person actually works. Without the list (opt-in turned off by the
person), the button turns `ai_assist.enabled` on or off as before. Policy is never stepped round: when policy
forces Assist off, or the app or model chosen isn't allowed, the button stays unavailable with its reason and a
press changes nothing (neither the list nor `ai_assist.enabled`). There is no per-host policy key today; one would
make the button unavailable on those hosts the same way. Every list change is a `Control` line in the AI record (`host_on` / `host_off`, §8), as a tick on the
page is.

**The robot button goes on only with an app that can answer (amended 2026-12-13, owner).** Before it goes on, the
app chosen is looked at off the UI thread (`detect`, and `models` for an app that lists them); no terminal text is
sent. With no app chosen, or one that isn't found, is signed out, or lists its models and has none of them chosen,
nothing changes (neither the list nor `ai_assist.enabled`) and a dialog says what is missing, with the way to
Settings › AI Assist or Cancel. Another app is never chosen in its place: `ai_assist.provider` stays `none` until
the person picks one. Programs set up for AI access (MCP) are not Assist apps. Turning off is never held up.

### 7. Performance budgets stay intact
- **Typing never waits on the AI.** The UI's key handler checks one local flag ("is an overlay visible and is this
  its key?") before forwarding; the key then goes to the PTY exactly as today. Assist is told "a key was pressed"
  without waiting: a counter moves on and the tab's worker is woken (a `Notify`, which never blocks and holds at
  most one wake-up); Assist reads the grid when it acts.
- All provider work runs on the core Tokio runtime: **debounced** (autocomplete after 300 ms without a key, Codex and
  Gemini 600 ms; remarks 700 ms; Claude Code 150 ms for both, but 300 ms after a request that was typed over, so slow
  typing doesn't send one at every key, after Tab, and while the screen doesn't show the last key yet, so a slow
  connection isn't taken for echo turned off; nothing for lines under 2
  characters), **one request in flight per session**, new input **cancels** the previous (per-request processes are ended; HTTP closed), and **stale results are dropped**:
  a result is shown only if the input line, cursor and session generation still match the request's. A soft cap of
  30 requests per minute per provider stops runaway cost.
- The grid is read once per request, after the debounce, for at most `context_lines` rows; never per key.
- Overlays redraw only their own strips (§5); the row images and the ADR 0021 R5 path are untouched.
- **Idle:** no timers when nothing is typed; a long-lived provider process blocks on its pipe. ~0 % idle CPU holds.
- **Start-up:** nothing about Assist runs before the first frame; detection and process start happen only when the
  person turns it on or opens its settings. Cold start < 300 ms holds; startup never waits on the network.
- **Memory:** Assist's state per tab is a few lines of text; the provider process is one per provider, not per tab,
  and runs outside Shellglow's process. < 15 MB per idle SSH tab holds.
- The ADR 0008 #4 budgets stay **acceptance tests** with Assist on and the fake provider set to answer slowly, and
  the benchmarks stay within 5 % of `main` (AGENTS.md).

### 8. Audit log entries
Into the existing AI access record (ADR 0013; one chained line per event, scrubbed by `Audit`):
- per request, one line when it is sent and one when it ends: `tool` = `assist.complete`, `assist.remark` or
  `assist.both`, `client` = provider id, `host` = host id (or `local`), `detail` = model and effort, `bytes` = request size on the
  first line and answer size on the second, `event` = `allowed` then `finished`, `failed` or `cancelled` (stale);
- `control` lines when Assist is turned on or off, the provider, model, effort or quick answers change, a host is
  opted in or out, `log_content` changes, or policy turns Assist off;
- **no content** unless `ai_assist.log_content` is on; then the request and answer go into `detail` after the
  same cleaning as a request (§3: plain, redact, secret scrub, host names replaced). Echo-off input can't be among
  them (§3).
- **Fails closed:** if the `allowed` line can't be written, nothing is asked (the request, or the Settings
  **Test**, ends with "the record of AI use can't be written").
- Call ids start at a random point each run, so ids from two runs never collide in the chained record.
- The Settings **Test** request is refused, with nothing sent, when policy turns Assist off or the kill switch is
  on.

### 9. Tests (red first, through the core interface)
With the fake provider and terminal fixtures, at least: ghost text never reaches PTY, grid, scrollback, copy or log;
Tab and every other key pass through unchanged with no suggestion visible; no suggestion in the alternate screen,
with echo off, while the shell draws its own suggestion, with a menu below the cursor, or when not at a prompt (with
and without OSC 133); accepting inserts text without a newline or control character, as a bracketed paste when
2004 is on; a remark appears for a known-bad command and clears when the line changes; echo-off input and redacted
secrets never reach the provider; policy off, kill switch on, or a host not opted in means no provider call; a slow
provider doesn't block typing and stale results are dropped; any tool call reported by a provider aborts the
request; the toolbar button sits between Save workspace and Files on this host with distinct off, on and unavailable states and a
translated accessible name (UI testing backend).

## Reversal of ADR 0003 #1
ADR 0003 #1 made Shellglow an MCP server with "no MCP client for now": Shellglow would never itself call AI. This
ADR amends that rule to: **Shellglow is an MCP server and has no MCP client. It may call AI models only through
the suggest-only `Assist` module defined here.** Why:
- Inline AI help in the terminal is a useful feature for people who already use an AI app.
- The risk #1 guarded against was an agent inside the app acting on sessions. Assist has no tools, can't type,
  run or open anything, and its AI apps run with their tools off; anything that acts still goes through MCP and its
  approvals.
- It doesn't make Shellglow an AI account holder: it uses apps the person already installed and signed into, or a
  local model, so no key or provider contract enters Shellglow.
- It is off by default, opt-in per host, enforceable off by policy, audited, and stopped by the kill switch.

## Consequences
- People with Claude Code, Codex, Gemini CLI or Ollama get inline help without giving Shellglow any credential.
- Text the person types at a prompt, plus a few lines of output, is sent to the vendor they chose. That is the
  point of the feature and is stated plainly in Settings → Assist; Ollama with a local model keeps it local.
- Codex and Gemini start one process per suggestion, so their suggestions are slower; Claude Code and Ollama are
  the responsive routes.
- Command Prompt users lose Right Arrow's "copy from the previous command" while a suggestion is visible. Esc
  closes a remark and still reaches the shell.
- Residual: the fallback prompt heuristic can miss unusual prompts (Assist then stays silent) or, rarely, take a
  program's own prompt for a shell's; the alternate-screen, echo and below-cursor checks still apply.
- Residual: hooks an organisation manages for Claude Code still run, and a Claude Code too old for safe mode still
  runs the person's own (`--setting-sources user`).
  Codex runs without the person's configuration and with no MCP servers; Gemini with no extensions, no MCP
  servers and no tools (§2). Shellglow never edits the person's own configuration files, only the settings file in
  its own empty folder. Any tool use still aborts the request.
- Residual: the redactor is pattern-based; a secret with no recognisable shape that the shell echoes on screen can
  be sent. Echo-off prompts don't have this problem; secrets typed in clear on a command line do.

## Not confirmed in the official documentation (so not relied on)
- **Claude Code:** listing models non-interactively (only the interactive `/model` picker is documented); the
  stream-JSON *input* line format and interrupt are documented through the Agent SDK, not as a CLI protocol of
  their own (Shellglow sends only plain user messages and cancels by discarding).
- **Codex CLI:** listing models (only Experimental `codex app-server` `model/list` and `codex debug models`); a
  long-lived mode that is not Experimental (`codex app-server` is Experimental); a `--version` flag (only its
  version line is read from it, and presence never rests on it: the program is found first, see "Finding an app").
- **Gemini CLI:** a reasoning-effort flag (only `thinkingConfig` in `settings.json` model aliases); listing models;
  a stable long-lived mode (ACP is experimental); a non-interactive sign-in check; what headless mode does with a
  tool that needs approval (any `tool_use` event aborts the request).
- **Network-device CLIs:** the key claims about Cisco IOS and Junos (Tab and `?`, Space on Junos) are common
  knowledge but were not re-read from Cisco's or Juniper's documentation this time (the fetch failed).

## Open questions, decided (2026-12-08, with the maintainer's approval of this ADR)
1. **Codex's model stays free text** until OpenAI marks `codex app-server` Stable. Settings › Assist offers a
   **Test** button that sends one made-up line (never terminal text, audited like any request) to check a typed
   model. Claude Code and Gemini CLI are free text too, with their documented aliases shown as hints; only Ollama
   lists its models (`/api/tags`).
2. **The one-row view shift stays.** A remark under the last row moves the drawn rows up one row while it shows;
   the terminal's size, and so the program's idea of the screen, never changes. Clicks are mapped through the same
   shift. No permanent gutter. **Amended 2026-12-22 (owner):** the shift is gone; a row is kept free while remarks are
   on (§5).
3. **`ollama_cloud` is allowed by default** in `ai_assist.allowed_providers` (policy can remove it), but it is never
   chosen for the person: it is only used when the person picks "Ollama cloud models" as the AI app, and only
   cloud models (those Ollama reports with a `remote_host`) are listed for it, local ones for "Ollama on this
   computer".

## Implementation notes (Phase 2)
- **Core:** `crate::assist` (state, rules, the `AssistProvider` seam with a `Fake`, the apps, context building and
  screen reading) and `engine::assist` (the `Core` methods the window calls). The UI calls `Core::assist_key` with
  every key before encoding it: one atomic flag is read first, so with Assist off a key costs a load; with it on,
  a key is taken only while what it acts on is shown, otherwise it is noted (a cheap state update, no I/O) and
  passes through. A per-tab worker task waits on a `Notify`; the generation counter makes new keys cancel and
  stale answers drop.
- **Shell marks:** the terminal records OSC 133 A/B/C/D and the text before the cursor at B. Without marks the
  prompt is learned at the first key on a quiet line (a known prompt ending), or at the first request.
- **Echo off:** Assist uses one heuristic everywhere (no termios read, which isn't available for remote shells): a
  printable key whose character the screen doesn't show within the quiet time, or a prompt that asks for a
  password, passphrase, PIN or token, marks the line off-limits until Enter. Nothing from such a line is sent.
- **Apps are injected** with `Core::set_assist_providers`; the window installs the real ones
  (`use_system_assist_apps`) only on a real run, never for pictures or tests, and none of them starts until used.
- **Claude Code** runs as one long-lived stream-JSON process (recycled after 20 requests or a model or effort
  change); if it can't be started or breaks, it is started again once, and only if that fails too does Assist fall
  back to one process per request. Stopping Assist (kill switch, turning it off, a provider change) ends the
  long-lived process at once even in the middle of an answer; an answer that arrives after a stop is dropped. A
  request takes the provider's stop count when it begins: one still waiting its turn behind a busy request when
  Assist is stopped never starts the app afterwards.
- **Stopping Codex and Gemini:** each keeps its running requests' process trees; stopping the provider (kill
  switch, turning Assist off, a provider change) ends them all at once, and a request stopped before or while its
  app starts never runs it. The engine also ends a request in flight as soon as Assist may no longer act (turned
  off, the kill switch, broadcast), and checks again between writing the request's audit line and asking the app.
- **Process trees:** every app is started in its own group and ended with everything it started: on Windows a job
  object (the process starts suspended, joins the job, then resumes, so nothing it starts escapes), elsewhere its
  own session and process group (`setsid`, then the group is killed). An app installed as a `.cmd` shim or a
  wrapper script therefore can't leave Node or another child running. **Fail closed:** on Windows, when the job
  can't be made or the paused app can't join it, the app is killed while still paused and the request fails; it
  never runs outside a job. On Linux the group is killed **before** the app is waited for, so the group's id can't
  have been given to another program meanwhile. AI apps are started from async tasks, which may run on any runtime
  thread, and the long-lived Claude Code outlives a request: Linux ties `PR_SET_PDEATHSIG` to the thread that
  started a process, not to Shellglow, so AI apps are started without it and rely on their group being killed
  when they are let go (and on stdin closing if Shellglow is killed). Password managers' programs, which the
  starting thread waits for, keep it.
- **Its folder:** the empty folder the apps run in may hold only Gemini's `.gemini/settings.json` (a plain file
  in a plain folder). Anything else there, or a link, and no app is started; Settings › Assist says why.
- **Bounds:** output is read one line at a time with a cap of 256 KiB per line and 1 MiB per run; any one answer
  is capped at 64 KiB for every app. An app that goes past a cap is ended and the request fails.
- **Device detection** (whether a host is a network device) is worked out once per tab and kept.
- **Codex** effort is passed as `-c model_reasoning_effort=<value>` without quotes (the value is one of a fixed
  list, so it can't carry shell syntax); Shellglow's instruction text avoids quotes and shell metacharacters so
  the Windows `.cmd` shims can't misread it.
- **Drawing:** the renderer makes a coverage-only strip for a suggestion or remark (`Renderer::paint_strip`) that
  the pane draws over its rows and colours from the theme tokens `assist-ghost`, `assist-remark-info`,
  `assist-remark-warning` and `assist-remark-error`; the row images are never touched. The pane's accessible
  description carries "Suggestion: …" and the remark.
- **Robot button:** in the terminal toolbar between **Save workspace** and **Files on this host** (the request's
  "Open folder"). Unavailable still takes the pointer and the keyboard so its tooltip can say why; pressing it
  then says why (policy, or an app policy doesn't allow) and changes nothing. A host not chosen is no longer a
  reason: the button is off there, and pressing it chooses the host (§6, amended 2026-12-09).
- **Name (2026-12-09, owner):** the feature is shown as **AI Assist** (European Portuguese **Assistente IA**):
  the Settings page and its menu line, the robot button's name and tooltip, the Keyboard shortcuts group and
  action, setting titles and the help. Internal ids stay as they were: the schema category and Settings page id
  `Assist`, the `ai_assist.*` keys, the `assist.*` actions and store key, the help anchor `settings-assist`, and
  the `assist` / `assist.complete` / `assist.remark` names in the AI record. The ADMX category, whose name is the
  schema category, keeps saying "Assist" so existing GPOs keep their place.

## Other options
- **Shellglow calling vendor APIs with keys in the vault** rejected; it makes
  Shellglow hold provider keys and contracts, which the feature request excludes.
- **Writing suggestions into the line through the shell** (as completion scripts do): rejected; it needs scripts on
  every host and puts AI text in the PTY.
- **Tab or Ctrl+Space to accept:** rejected, see §4.
- **A permanent one-row gutter for remarks:** simpler drawing, but costs a row of output all the time. **Amended
  2026-12-22 (owner):** chosen after all, only while remarks are on for the host (§5).
- **For a remark on the last row (2026-12-22):** over the input line, the rows above it making room: rejected by the
  owner, a remark belongs under its line. Over the newest row of output: it hides what the person may be reading. No
  remark there: that would leave hardly any, since the input line is usually on the last row.

## Sources (official documentation, read 2026-12-08)
- Claude Code CLI reference (`-p`, `--model`, `--effort`, `--input-format`, `--output-format`, `--tools`,
  `--disallowedTools`, `--strict-mcp-config`, `--setting-sources`, `--no-session-persistence`, `--max-turns`,
  `--system-prompt`, `-v`, `claude auth status`): <https://code.claude.com/docs/en/cli-reference>
- Claude Code headless mode (bare mode doesn't use the subscription login; stream-JSON; partial messages):
  <https://code.claude.com/docs/en/headless>
- Claude Code model configuration (aliases, effort levels per model, default `medium` for Sonnet 5.5):
  <https://code.claude.com/docs/en/model-config>
- Claude Agent SDK streaming input and interrupt: <https://code.claude.com/docs/en/agent-sdk/streaming-vs-single-mode>
- Codex CLI command reference (maturity of `exec`, `app-server`, `debug models`; `--model`, `-c`, `--sandbox`,
  `--ephemeral`, `--skip-git-repo-check`): <https://developers.openai.com/codex/cli/reference> and
  <https://learn.chatgpt.com/docs/developer-commands.md?surface=cli>
- Codex non-interactive mode (`codex exec`, `--json`, stdin prompt, read-only sandbox default):
  <https://learn.chatgpt.com/docs/non-interactive-mode>
- Codex configuration reference (`model`, `model_reasoning_effort`, `features.shell_tool`, `web_search`):
  <https://learn.chatgpt.com/docs/config-file/config-reference>
- Codex app server (`model/list`, `thread/start`, `turn/start` with `effort`, `turn/interrupt`):
  <https://learn.chatgpt.com/docs/app-server>
- Gemini CLI reference (`-p`, `-m`, aliases, `-o stream-json`, `--approval-mode`, `--experimental-acp`, `-v`):
  <https://geminicli.com/docs/cli/cli-reference/> and
  <https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/cli-reference.md>
- Gemini CLI headless mode: <https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/headless.md>
- Gemini CLI model selection: <https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/model.md>
- Gemini CLI configuration (`modelConfigs` with `thinkingConfig`, `tools.core` as an allowlist that replaces,
  `tools.exclude` merged as a union, `mcp.allowed`, `--acp`, `-e`/`--extensions`, `--allowed-mcp-server-names`):
  <https://github.com/google-gemini/gemini-cli/blob/main/docs/reference/configuration.md>
- Gemini CLI trusted folders (workspace settings ignored when untrusted; headless runs refuse an untrusted
  folder): <https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/trusted-folders.md>
- Codex CLI reference, `--ignore-user-config` and `-c key=value` parsed as TOML (read 2026-12-09):
  <https://developers.openai.com/codex/cli/reference>; `codex exec`'s option definitions (read 2026-12-09):
  <https://github.com/openai/codex/blob/main/codex-rs/exec/src/cli.rs>
- Gemini CLI settings files, `GEMINI_CLI_SYSTEM_SETTINGS_PATH` and system settings taking precedence over all
  others (read 2026-12-09):
  <https://github.com/google-gemini/gemini-cli/blob/main/docs/reference/configuration.md#settings-files>
- Ollama API: <https://docs.ollama.com/api/introduction>, <https://docs.ollama.com/api/generate>,
  <https://docs.ollama.com/api/tags> (`remote_host`), <https://docs.ollama.com/capabilities/thinking>,
  <https://docs.ollama.com/api-reference/get-version>, <https://docs.ollama.com/faq> (binds 127.0.0.1:11434),
  <https://docs.ollama.com/cloud>
- fish autosuggestions and key bindings: <https://fishshell.com/docs/current/interactive.html>
- zsh-autosuggestions: <https://github.com/zsh-users/zsh-autosuggestions>
- PSReadLine functions (`MenuComplete` on Ctrl+Space, `NextWord` on Ctrl+RightArrow, `AcceptSuggestion`):
  <https://learn.microsoft.com/en-us/powershell/module/psreadline/about/about_psreadline_functions>
