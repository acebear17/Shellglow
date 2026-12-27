# Architecture decision records

Each record explains one decision: its context, what was chosen and why. Read the ones for an area before changing it. A new decision gets the next number and the status `Proposed` (see `CONTRIBUTING.md`). Numbers 0042–0044, 0047 and 0048 were never used.

| Number | Title | Status |
|---|---|---|
| [0001](0001-foundations.md) | Foundations | Accepted |
| [0002](0002-platform-rules.md) | Platform rules | Accepted |
| [0003](0003-ui-toolkit-and-mcp.md) | UI toolkit confirmed; MCP integration | Accepted |
| [0004](0004-runtime-data-and-enterprise-management.md) | Runtime budgets, data, and enterprise management | Accepted |
| [0005](0005-company-customisation.md) | Company customisation via policy | Accepted |
| [0006](0006-password-manager-integration.md) | Password manager integration: 1Password, Proton Pass, Passbolt, Bitwarden | Accepted |
| [0007](0007-repo-governance-and-cross-cutting.md) | Repo governance and cross-cutting rules | Accepted |
| [0008](0008-initial-build-decisions.md) | Decisions for the initial build | Accepted |
| [0009](0009-servers-built-in.md) | Servers built in | Accepted |
| [0010](0010-how-assistants-reach-the-app.md) | How AI programs reach the app | Accepted |
| [0011](0011-ai-rules-for-commands.md) | How rules for commands are read | Accepted |
| [0012](0012-files-opened-outside.md) | Files opened outside | Accepted |
| [0013](0013-audit-record.md) | The AI access record | Accepted |
| [0014](0014-system-tray.md) | System tray | Accepted |
| [0015](0015-password-managers.md) | Password managers | Accepted |
| [0016](0016-ai-access-per-program-rules-notices-and-web-assistants.md) | AI access per program, standing rules, notices, and assistants on the web | Accepted |
| [0017](0017-linux-x11-first-and-desktop-integration.md) | Linux: X11 first, and fitting into the desktop | Accepted |
| [0018](0018-owner-only-ai-pipe-on-windows.md) | The AI pipe on Windows lets in only its own account | Accepted |
| [0019](0019-updates-from-github-releases.md) | Updates from the project's GitHub releases, in the app | Accepted |
| [0020](0020-vault-file-cryptography-and-user-binding.md) | Vault file: post-quantum cryptography and binding to the signed-in user | Accepted |
| [0021](0021-amendments-to-the-founding-adrs.md) | Amendments to ADRs 0002–0008: AI access, renderer, unsafe code and updates | Accepted |
| [0022](0022-recovery-codes.md) | Recovery codes: a new vault key with each new code, and no saving to a file | Accepted |
| [0023](0023-passbolt-without-its-command-line-program.md) | Passbolt without its command-line program | Accepted |
| [0024](0024-firewall-rules-follow-the-servers.md) | Firewall rules follow the servers | Accepted |
| [0025](0025-logins-from-password-managers-matched-to-hosts.md) | Logins from password managers, matched to hosts | Accepted |
| [0026](0026-help-window.md) | A help window, opened where the person is | Accepted |
| [0027](0027-a-pin-kept-in-the-vault-and-the-master-password-first.md) | A PIN kept in the vault, the master password first, and a PIN at start | Accepted |
| [0028](0028-checking-whether-saved-hosts-answer.md) | Checking whether saved hosts answer | Accepted |
| [0029](0029-snippet-variables-and-the-shell.md) | Snippet variables and the server's shell | Accepted |
| [0030](0030-network-scan-kinds.md) | Kinds of network scan: ping, fast, regular and intense | Accepted |
| [0031](0031-password-manager-sdks-and-bundling.md) | Password managers through their SDKs, KeePassXC, and what Shellglow brings with it | Accepted |
| [0032](0032-in-terminal-ai-assist.md) | In-terminal AI assist ("Assist") | Accepted |
| [0033](0033-settings-menu-and-keyboard-shortcuts.md) | Settings in groups, and keyboard shortcuts a person can change | Accepted |
| [0034](0034-branded-windows-installers.md) | Branded Windows installers | Accepted |
| [0035](0035-vault-credential-text.md) | Unicode input for vault passwords and PINs | Superseded by 0039 |
| [0036](0036-vault-format-migration.md) | Isolate a migrated vault from 0.1.0 writers | Superseded by 0039 |
| [0037](0037-ai-access-programs-policy-allows.md) | Policy can choose which AI programs may use AI access | Accepted |
| [0038](0038-embedded-remote-desktops.md) | Remote desktops (RDP and VNC) in tabs and panes | Accepted |
| [0039](0039-vault-credentials-in-nfc.md) | Vault passwords and PINs in NFC | Accepted |
| [0040](0040-remote-desktop-security-and-policy.md) | Remote desktops: certificates, sign-in, clipboard and policy | Accepted |
| [0041](0041-untrusted-x11-forwarding.md) | Untrusted X11 forwarding as a choice | Accepted |
| [0045](0045-openssh-configuration.md) | Reading and resolving OpenSSH configurations | Accepted |
| [0046](0046-system-openssh-transport.md) | An optional transport through the system's OpenSSH client | Accepted |
| [0049](0049-lua-automation-engine.md) | Lua automation engine | Accepted |
| [0050](0050-transfer-capabilities-versions-and-durable-queue.md) | Transfer capabilities, file versions and a durable queue | Accepted |
| [0051](0051-transfer-policy-limits-and-narrow-automation.md) | Transfer policy, fair limits and a narrow automation interface | Proposed |
| [0052](0052-transfer-integrity-verification.md) | Transfer integrity verification | Accepted |
| [0053](0053-transfers-scheduled-inside-the-app.md) | Transfers scheduled inside the app | Accepted |
| [0054](0054-highlighting-profiles.md) | Highlighting profiles a person and an organisation can change | Accepted |
| [0055](0055-native-text-editor-and-diff-viewer.md) | A native text editor, diff viewer and hex viewer, as crates of their own | Proposed |
| [0056](0056-containing-the-script-worker.md) | Containing the script worker | Accepted |
| [0057](0057-one-running-shellglow-for-each-account.md) | One running Shellglow for each account | Accepted |
| [0058](0058-locking-the-vault-with-the-computer.md) | Locking the vault with the computer | Proposed |
| [0059](0059-one-memory-limit-for-all-scrollback.md) | One memory limit for all scrollback, with old lines kept compactly | Accepted |
| [0060](0060-one-way-to-replace-a-file.md) | One way to put a file in another's place | Accepted |
| [0061](0061-webdav-azure-blob-and-google-cloud-storage.md) | WebDAV, Azure Blob Storage and Google Cloud Storage as places for files | Accepted |
| [0062](0062-digest-md5-sign-in-for-webdav.md) | Digest MD5 sign-in for WebDAV, with `md-5` | Accepted |
| [0063](0063-recommended-policy-is-a-starting-value.md) | Recommended policy is a starting value | Accepted |
| [0064](0064-the-account-opens-the-vault-at-the-start-only.md) | The account opens the vault at the start only | Accepted |
| [0065](0065-local-shells-say-which-folder-they-are-in.md) | Local shells say which folder they are in | Accepted |
| [0066](0066-fuzzing-what-servers-and-files-send.md) | Fuzzing what servers and files send | Proposed |
| [0067](0067-shellglow-on-macos.md) | Shellglow on macOS: an app signed ad hoc, tied to the login keychain | Accepted |
| [0068](0068-encrypted-sync-through-a-folder-the-person-owns.md) | Encrypted sync through a folder the person owns | Proposed |
| [0069](0069-shellglow-in-the-arch-user-repository.md) | Shellglow in the Arch User Repository | Proposed |
