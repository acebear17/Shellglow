# Organisation policies {#policies}

An organisation can set Shellglow up for the people who use it: choose settings for them, lock some, limit what AI programs may do, give a list of hosts, and add its own name and logo. These choices are called policies. They are set by an administrator, never from inside Shellglow.

There are two kinds:

- **Managed** policies decide a setting. It shows **Managed by your organisation** (or **Managed by** and its name), and can't be changed in Shellglow.
- **Recommended** policies only choose the starting value. The setting shows **Recommended by your organisation**, and you can still change it in **Settings**. **Use recommended** goes back to it.

Policies can be set for the whole computer or for one person. Almost every setting in Shellglow can be set by policy, and some, such as the vault's rules and the list of password managers allowed, only by policy.

An organisation can also turn off whole features: forwarding, snippets, macros, scripts, and opening files over SFTP. Their buttons are then greyed out, and the page or the button says so and who decided it. What you saved stays.

A value Shellglow can't use (out of range, misspelt, a logo that is too large) is ignored and listed as such. It never stops Shellglow from starting.

Only a managed policy that turns updates off stops Shellglow from updating itself; other policies leave updates as they are. See [Updates managed by your organisation](#updates-managed).

@index: policies; organisation; managed; recommended; administrator; Managed by your organisation; Group Policy

## Which value applies {#policies-order}

Shellglow uses the first of these that is set:

1. Managed policy for the computer.
2. Managed policy for the person.
3. Your own setting.
4. Recommended policy for the computer.
5. Recommended policy for the person.
6. Shellglow's default.

#### AI access is different

For AI access, every managed policy that is set applies at once, and each can only make things stricter than your own setting: a smaller **Highest AI permission**, fewer AI programs, hosts, tools or folders, more commands AI may never run, or a shorter time before AI access turns itself off. Policy can turn AI access off, but never on: only you can turn it on. A rule that can't be read turns AI access off. See [Rules](#ai-rules).

The same goes for what AI programs do on their own:

- **How much AI programs do on their own** (ai_access.autonomy): as a policy, this is the highest profile people can use, also when they raise one for a while. The values are **assisted**, **semi** and **full**.
- Raising a profile for a while (ai_access.elevation_allowed, not shown in Settings): policy can forbid it, never allow it. **Raise a profile for at most (minutes)** (ai_access.elevation_minutes) can only be made shorter.
- The limits (ai_access.window_minutes, ai_access.max_changes_per_window, ai_access.max_changes_per_minute, ai_access.max_failures and ai_access.max_hosts): each can only be made smaller.
- Ways AI programs may work (ai_access.session_handling_allowed, not shown in Settings): which of **background**, **dedicated** and **ask** people may choose under **AI session handling**. Leave out **background** to have every command shown. Leave only **dedicated** to give each program a tab of its own. When a person's choice isn't listed, the most visible listed way is used: dedicated, then ask, then background. List **background** or **dedicated** with **ask**: **ask** alone leaves nothing to choose, and AI programs can then run no commands or snippets.
- **Let me share my terminals with AI programs** (ai_access.share_terminals): policy can turn it off, never on.

The other settings for AI terminals (ai_terminals.handling, ai_terminals.focus_new, ai_terminals.reuse, ai_terminals.keep_open and ai_terminals.activity_marks) follow the usual order above. See [Profiles](#ai-profile), [Limits and pausing](#ai-limits) and [Where AI programs work](#ai-where).

Someone who used AI access before there were profiles, and hasn't chosen one, works without a profile and without limits. For them, the highest profile from a policy applies at once, and a limit from a managed policy always applies. A recommended one doesn't apply until they choose a profile.

A recommended policy only makes the starting value stricter, and you can change it.

Some security lists work the same way, such as the SSH algorithms Shellglow may offer: policy can only remove from them.

#### Values must be exact

Values must be written exactly as the policy's explanation shows them: spelling, hyphens, underscores and upper or lower case all count. In a list with fixed values, one wrong entry makes Shellglow ignore the whole policy, not only that entry. The policy then has no effect, so what it was meant to limit is not limited by it. Other policies and your own settings still apply, and Shellglow still starts.

Claude is where this is easiest to get wrong:

- **AI programs allowed** (ai_access.allowed_programs): **claude-code** is Claude Code, and **claude** is Claude Desktop.
- **AI apps that AI Assist may use** (ai_assist.allowed_providers): **claude_code** is Claude Code. Claude Desktop isn't available there.

For example, to let only Claude Code and Codex reach Shellglow through MCP, set **AI programs allowed** to **claude-code** and **codex**, each on its own line, and turn **Allow assistants on the web** (ai_access.web_allowed) off: the list doesn't limit assistants on the web. Then check that both policies are **In effect**, not **Ignored**: see [Seeing the policies in effect](#policies-see).

That doesn't limit AI Assist, which has its own list (ai_assist.allowed_providers) and can be turned off (ai_assist.enabled). Programs are told apart by a key in their own settings, which other software you run can read: the list keeps out programs that aren't approved, but is no protection against hostile software.

The profile and the ways AI programs may work have fixed values too: **assisted**, **semi** and **full** for ai_access.autonomy, and **background**, **dedicated** and **ask** for ai_access.session_handling_allowed. A value written another way, such as semi-autonomous, makes Shellglow ignore that policy, and then it limits nothing.

@index: precedence; which value applies; machine policy; user policy; AI access policy; tightens only; exact values; misspelt policy; claude-code; claude_code; highest profile; AI limits policy; ai_access.autonomy; ai_access.session_handling_allowed

## On Windows {#policies-windows}

On Windows, policies are kept in the registry:

- Managed, for the computer: **HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Shellglow**.
- Managed, for the person: **HKEY_CURRENT_USER\SOFTWARE\Policies\Shellglow**.
- Recommended: the **Recommended** key under each of these.

Each value is named after the setting's key (for example **updates.check**). On and off, and numbers, are DWORD values (1 is on, 0 is off); text is REG_SZ; a list is REG_MULTI_SZ.

Shellglow comes with an administrative template, **shellglow.admx** with its English **.adml**, so policies can be set with Group Policy or Microsoft Intune without editing the registry.

#### Defaults from the installer

When the Windows installer installs for everyone on the computer, it accepts three properties, SHELLGLOW_UPDATES_CHECK, SHELLGLOW_AI_ACCESS and SHELLGLOW_LANGUAGE, and writes them as recommended policy for the computer: people can still choose otherwise. Installing for one person, it ignores them, because an ordinary account can't write policies: set them by Group Policy instead. A silent install is for one person unless the command line has ALLUSERS=1.

@index: Windows registry; ADMX; ADML; Group Policy; Intune; HKEY_LOCAL_MACHINE; MSI properties; ALLUSERS

## On Linux and macOS {#policies-linux}

On Linux and macOS, policies are JSON files:

- Managed: **/etc/shellglow/policies/managed/**, any file ending in **.json**.
- Recommended: **/etc/shellglow/policies/recommended/**, any file ending in **.json**.

Each file holds one JSON object whose names are the settings' keys, such as **"updates.check": false**. Files are read in name order, and a later file wins over an earlier one. A limit is the exception: a later file can make it stricter, never looser. Folder lists are compared name by name, so name the same folders in each. A JSON schema for these files comes with Shellglow, to check them before they are deployed.

These folders should be writable by administrators only, so that people can't change their own managed policies. The folders and files must belong to root, and neither their group nor other users may write to them. Shellglow reports anything else and does not use it.

The Flatpak reads the same folders, from the computer it runs on. A person can take that access away from their own Flatpak with **flatpak override**: Shellglow then reports the policies as unreadable, but can't apply them. Where policies must hold, install the `.deb` or `.rpm` instead.

@index: Linux policies; macOS policies; JSON; /etc/shellglow/policies; managed folder; recommended folder

## Seeing the policies in effect {#policies-see}

To see what your organisation decided:

1. Open **Settings**, then **About**.
2. Press **Policies**. The button is there only when at least one policy is set.

**Policies** lists every value set by a policy: its key and value, where it comes from (**Managed for this computer**, **Managed for you**, **Recommended for this computer** or **Recommended for you**) and what became of it:

- **In effect**: Shellglow uses it.
- **Not in effect: a stronger policy decides it**, with the source that wins.
- **Not in effect: you chose another value**, for a recommended value you changed.
- **Ignored**, with the reason, when the value can't be used.

Press **Back** to return to **About**. Settings decided by a policy also show this on the **Settings** pages themselves.

@index: Policies; About; policies in effect; In effect; Ignored; Managed for this computer

## Your organisation's name and logo {#policies-branding}

An organisation can make Shellglow its own. Each of these appears only when it is set:

- Its **name**: Shellglow then says **Managed by** and that name wherever it would say **Managed by your organisation**. The window title has it too (**Shellglow for** your organisation).
- An **accent colour**, in place of the one chosen in **Settings**. A colour too faint to read is adjusted.
- A **logo** at the top of the bar on the left, in place of Shellglow's (a square one fits best), a logo shown for a moment while Shellglow opens, and one on the **About** page.
- Something added to the window title.
- A **notice** shown each time Shellglow starts, titled **A notice from your organisation**. When it must be accepted, it stays until you choose **Accept** or **Decline and quit**, which closes Shellglow; closing the window declines it too.
- A welcome message, shown once at each start and on the **About** page.
- Helpdesk details on the **About** page: a name, an email address, a phone number and a **Helpdesk website**, plus useful links.

The **About** page always keeps Shellglow's own lines, with **Powered by Shellglow**.

An organisation can also give everyone a list of hosts, shown under **Managed by your organisation** in the host list: see [Hosts](#hosts).

@index: branding; company name; logo; accent colour; helpdesk; notice; welcome message; Powered by Shellglow
