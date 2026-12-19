<!-- SPDX-License-Identifier: GPL-3.0-only -->
# OpenSSH configuration compatibility

Shellglow reads `~/.ssh/config` the way `ssh` does and turns its hosts into Shellglow hosts. It never writes to your SSH configuration, and it runs nothing from it while reading, importing or previewing.

## Import your configuration

Import from this computer's OpenSSH reads `~/.ssh/config` with the files it includes. Opening a single config file instead reads only that file: an `Include` in a file from somewhere else is named, not followed.

The preview shows each host and warns about what would run or be sent when you connect, such as a `ProxyCommand`. Nothing is added until you accept it.

To keep a block out of an import, put `# shellglow:ignore` in it.

## How values are resolved

- The first value found wins, as in OpenSSH. `IdentityFile`, `CertificateFile`, `LocalForward`, `RemoteForward`, `DynamicForward` and `SendEnv` add up.
- `Host` takes several patterns, `*`, `?` and `!`. Patterns are case-sensitive, as in OpenSSH.
- `Match` supports `all`, `host`, `originalhost`, `user`, `localuser`, `tagged`, `final` and `canonical`. `sessiontype` and `command` need to know what is being opened, so an import leaves them undecided.
- `Match exec` is never run. `Match localnetwork` and `Match version` are never evaluated. Their blocks stay inactive, and Shellglow says so.
- `~`, `${NAME}` and `%` tokens are expanded where OpenSSH expands them.
- `Include` is followed only inside `~/.ssh` and the system SSH folder (`/etc/ssh`, or `%ProgramData%\ssh` on Windows), links included. Up to 16 levels, 256 files, 4 MiB a file and 16 MiB in all. Going over a limit is an error, never a partly read list.

## What happens to each directive

| Word | Meaning |
|---|---|
| native | Shellglow's own SSH engine applies it |
| partial | It applies part of it; the last column says which |
| preserved | Kept with the host and written back on export, not applied |
| Shellglow setting | Shellglow's settings and your organisation's policy decide it for every host |
| system client only | Only OpenSSH's own `ssh` can apply it. Shellglow can't connect through it yet, so today it is kept and not applied |
| deprecated | OpenSSH ignores it too |

A directive missing from the table is reported as unknown and kept.

<!-- matrix:start -->
| Directive | Support | Runs a program | Policy key | What Shellglow does |
|---|---|---|---|---|
| `Host` | native |  |  | Resolved by Shellglow: patterns, negation and several patterns per line. |
| `Match` | partial |  |  | host, originalhost, user, localuser, tagged, all, final, canonical, sessiontype and command are evaluated; exec and localnetwork are never run and their blocks stay inactive. |
| `AddKeysToAgent` | preserved |  |  | Shellglow never adds keys to an agent. |
| `AddressFamily` | preserved |  |  | The native engine uses whichever address answers. |
| `BatchMode` | preserved |  |  | Shellglow asks in the window, never on a terminal. |
| `BindAddress` | system client only |  |  | Only the system client binds a local address. |
| `BindInterface` | system client only |  |  | Only the system client binds a local interface. |
| `CanonicalDomains` | system client only |  |  | Canonicalisation needs DNS lookups Shellglow does not make while reading a configuration. |
| `CanonicalizeFallbackLocal` | system client only |  |  | See CanonicalizeHostname. |
| `CanonicalizeHostname` | system client only |  |  | Names are not canonicalised; a final pass is still made, with the name as written. |
| `CanonicalizeMaxDots` | system client only |  |  | See CanonicalizeHostname. |
| `CanonicalizePermittedCNAMEs` | system client only |  |  | See CanonicalizeHostname. |
| `CASignatureAlgorithms` | Shellglow setting |  | `ssh.host_key_algorithms` | Shellglow's algorithm settings apply. |
| `CertificateFile` | partial |  |  | The first user certificate is read at connection time and offered only with a matching key. Other certificates are kept. |
| `ChannelTimeout` | preserved |  |  | Not applied by the native engine. |
| `CheckHostIP` | preserved |  |  | The native engine checks the host key against the name only. |
| `Ciphers` | Shellglow setting |  | `ssh.ciphers` | Shellglow's cipher list (and policy) applies; the host's list is compared with it. |
| `ClearAllForwardings` | preserved |  |  | Shellglow's forwards are started one by one. |
| `Compression` | native |  | `ssh.compression` | Applied, unless policy decides it. |
| `ConnectionAttempts` | preserved |  |  | Shellglow tries once, then reconnects by its own setting. |
| `ConnectTimeout` | preserved |  |  | Shellglow waits by its own limit. |
| `ControlMaster` | system client only |  |  | The native engine shares one connection per host by itself. |
| `ControlPath` | system client only |  |  | See ControlMaster. |
| `ControlPersist` | system client only |  |  | See ControlMaster. |
| `DynamicForward` | native |  | `forwarding.enabled` | Applied as a SOCKS forward on TCP ports; Unix sockets are kept, not used. |
| `EnableEscapeCommandline` | system client only |  |  | Shellglow has no escape command line. |
| `EnableSSHKeysign` | system client only | yes | `ssh_config.local_commands` | Host-based sign-in is left to the system client. |
| `EscapeChar` | system client only |  |  | Shellglow has no escape character. |
| `ExitOnForwardFailure` | preserved |  |  | A forward that fails is reported, the connection stays. |
| `FingerprintHash` | preserved |  |  | Shellglow shows SHA-256 fingerprints. |
| `ForkAfterAuthentication` | system client only |  |  | Only the system client goes to the background. |
| `ForwardAgent` | native |  | `ssh.agent_forwarding` | yes and no are applied, unless policy decides it; a socket path turns it on with the system agent, not that socket. |
| `ForwardX11` | native |  | `ssh.x11_forwarding` | Applied, unless policy decides it. |
| `ForwardX11Timeout` | preserved |  |  | Not applied by the native engine. |
| `ForwardX11Trusted` | native |  | `ssh.x11_untrusted` | Applied. Policy can require untrusted forwarding, never trusted. |
| `GatewayPorts` | Shellglow setting |  | `forwarding.allow_non_loopback_bind` | Shellglow's forwarding settings decide who may connect. |
| `GlobalKnownHostsFile` | partial |  |  | Resolved, so the files can be imported; the native engine keeps its own list of server keys. |
| `GSSAPIAuthentication` | system client only |  |  | Kerberos sign-in is left to the system client. |
| `GSSAPIDelegateCredentials` | system client only |  |  | See GSSAPIAuthentication. |
| `HashKnownHosts` | preserved |  |  | Shellglow keeps its own list of server keys. |
| `HostbasedAcceptedAlgorithms` | system client only |  |  | Host-based sign-in is left to the system client. |
| `HostbasedAuthentication` | system client only |  |  | Host-based sign-in is left to the system client. |
| `HostKeyAlgorithms` | Shellglow setting |  | `ssh.host_key_algorithms` | Shellglow's host key list (and policy) applies. |
| `HostKeyAlias` | partial |  |  | Resolved and used to find the server's key when known hosts are imported; the native engine looks keys up by address. |
| `Hostname` | native |  |  | Applied. |
| `IdentitiesOnly` | partial |  |  | yes with an IdentityFile stops agent keys being tried for the host. |
| `IdentityAgent` | partial |  | `ssh.agent` | none turns the agent off and SSH_AUTH_SOCK means the system agent; another socket is kept, not used. |
| `IdentityFile` | partial |  |  | Tries local keys in order, skipping missing files. Additional paths must be literal or start with ~/. |
| `IgnoreUnknown` | native |  |  | Unknown directives it names are not reported as errors. |
| `Include` | native |  |  | Followed inside approved folders, with limits (docs/adr/0045). |
| `IPQoS` | preserved |  |  | Not applied by the native engine. |
| `KbdInteractiveAuthentication` | preserved |  |  | Shellglow offers every sign-in method the server accepts. |
| `KbdInteractiveDevices` | preserved |  |  | Not applied by the native engine. |
| `KexAlgorithms` | Shellglow setting |  | `ssh.kex` | Shellglow's key exchange list (and policy) applies. |
| `KnownHostsCommand` | preserved | yes | `ssh_config.local_commands` | Never run; kept as inactive text. |
| `LocalCommand` | preserved | yes | `ssh_config.local_commands` | Never run by the native engine; kept as inactive text. |
| `LocalForward` | native |  | `forwarding.enabled` | Applied on TCP ports; Unix sockets are kept, not used. |
| `LogLevel` | preserved |  |  | Shellglow keeps its own logs. |
| `LogVerbose` | preserved |  |  | Shellglow keeps its own logs. |
| `MACs` | Shellglow setting |  | `ssh.macs` | Shellglow's MAC list (and policy) applies. |
| `NoHostAuthenticationForLocalhost` | preserved |  |  | Shellglow checks every server key. |
| `NumberOfPasswordPrompts` | preserved |  |  | Shellglow asks in the window. |
| `ObscureKeystrokeTiming` | preserved |  |  | Not applied by the native engine. |
| `PasswordAuthentication` | preserved |  |  | Shellglow offers every sign-in method the server accepts. |
| `PermitLocalCommand` | preserved |  |  | Shellglow never runs LocalCommand itself. |
| `PermitRemoteOpen` | preserved |  |  | Not applied by the native engine. |
| `PKCS11Provider` | system client only | yes | `ssh_config.local_commands` | Loads a library: never loaded by Shellglow, and kept inactive. |
| `Port` | native |  |  | Applied. |
| `PreferredAuthentications` | preserved |  |  | Shellglow tries the host's key, then the agent, then a password. |
| `ProxyCommand` | native | yes | `ssh_config.local_commands` | Runs a local program: named before its host is imported, and never run when policy forbids it. |
| `ProxyJump` | native |  |  | Applied, hop by hop. |
| `ProxyUseFdpass` | system client only |  |  | Only the system client takes a passed descriptor. |
| `PubkeyAcceptedAlgorithms` | Shellglow setting |  | `ssh.allow_legacy_algorithms` | For a person's own keys Shellglow picks the algorithm; older ones only where its setting (or policy) allows them. |
| `PubkeyAuthentication` | preserved |  |  | Shellglow offers every sign-in method the server accepts. |
| `RefuseConnection` | preserved |  |  | A host that refuses connections is reported. |
| `RekeyLimit` | preserved |  |  | The native engine rekeys by its own limits. |
| `RemoteCommand` | native |  |  | Applied. |
| `RemoteForward` | native |  | `forwarding.enabled` | Applied on TCP ports; Unix sockets are kept, not used. |
| `RequestTTY` | preserved |  |  | Shellglow asks for a terminal for every shell. |
| `RequiredRSASize` | preserved |  |  | Shellglow's algorithm settings apply. |
| `RevokedHostKeys` | preserved |  |  | Not applied by the native engine. |
| `SecurityKeyProvider` | system client only | yes | `ssh_config.local_commands` | Loads a library: never loaded by Shellglow, and kept inactive. |
| `SendEnv` | preserved |  |  | Shellglow sends the variables SetEnv names. |
| `ServerAliveCountMax` | preserved |  |  | The native engine gives up after three missed answers. |
| `ServerAliveInterval` | native |  | `ssh.keepalive_secs` | Applied, unless policy fixes it. |
| `SessionType` | preserved |  |  | Shellglow opens the kind of session asked for. |
| `SetEnv` | native |  |  | Applied; TERM sets the terminal type. |
| `StdinNull` | system client only |  |  | Only the system client reads no input. |
| `StreamLocalBindMask` | preserved |  |  | Unix socket forwards are not used. |
| `StreamLocalBindUnlink` | preserved |  |  | Unix socket forwards are not used. |
| `StrictHostKeyChecking` | Shellglow setting |  | `ssh.strict_host_keys` | Shellglow's setting for unknown host keys (and policy) applies. |
| `SyslogFacility` | preserved |  |  | Shellglow keeps its own logs. |
| `Tag` | native |  |  | Resolved, for Match tagged. |
| `TCPKeepAlive` | preserved |  |  | Not applied by the native engine. |
| `Tunnel` | system client only |  |  | Only the system client opens tun devices. |
| `TunnelDevice` | system client only |  |  | See Tunnel. |
| `UpdateHostKeys` | preserved |  |  | Shellglow keeps its own list of server keys. |
| `User` | native |  |  | Applied. |
| `UserKnownHostsFile` | partial |  |  | Resolved, so the files can be imported; the native engine keeps its own list of server keys. |
| `VerifyHostKeyDNS` | preserved |  |  | Shellglow does not look host keys up in DNS. |
| `VersionAddendum` | preserved |  |  | Not applied by the native engine. |
| `VisualHostKey` | preserved |  |  | Shellglow shows fingerprints in the window. |
| `WarnWeakCrypto` | preserved |  |  | Shellglow's algorithm settings decide what is offered. |
| `XAuthLocation` | preserved | yes | `ssh_config.local_commands` | Not used: Shellglow finds xauth itself for untrusted X11 forwarding; kept as inactive text. |
| `Cipher` | deprecated |  |  | SSH protocol 1 only. |
| `CompressionLevel` | deprecated |  |  | Removed from OpenSSH. |
| `Protocol` | deprecated |  |  | Only protocol 2 exists. |
| `RhostsRSAAuthentication` | deprecated |  |  | SSH protocol 1 only. |
| `RSAAuthentication` | deprecated |  |  | SSH protocol 1 only. |
| `UsePrivilegedPort` | deprecated |  |  | Removed from OpenSSH. |
| `UseRoaming` | deprecated |  |  | Removed from OpenSSH. |
<!-- matrix:end -->

## Refresh and inspection

In Import, choose OpenSSH and select the same file again. The preview matches the source path and original case-sensitive Host name, even after a local rename. Choose Effective OpenSSH settings to inspect the file, line, resolved connection values, jump chain and restrictions. Commands and environment values are omitted from this view. The preview still names proxy commands before approval.

Review the old and new endpoints and keep-alive intervals. Apply changes accepts the listed replacements together. Cancel preserves every saved value. Removed hosts stay saved. Existing credentials, forwarding, proxy and jump choices, notes, groups, labels and trust records are retained. Edit these separately when needed. A renamed declaration is a new name. Imports made without source information cannot be matched reliably.

## Export

The app exports hosts in Shellglow's own format and has no export to an OpenSSH config. Code built on the engine can write one with `import::export_ssh_config_with_notes`, which returns text and never touches your files. It keeps unknown directives, every identity file, forwards, aliases, order and the comments above a host. Directives that run a program and were kept inactive are written as comments. It lists what it had to leave out, rename or simplify.

Sharing hosts without passwords and keys also leaves out the extra key files, inactive programs and source paths kept from an OpenSSH config.

## For administrators

| Policy key | Effect |
|---|---|
| `ssh_config.local_commands` | `off` stops every proxy command, those of saved hosts included |
| `ssh_config.local_source` | Whether Shellglow may list the hosts in `~/.ssh/config` directly. Off by default. Manual and watch enable inspection of this source in the import preview |
| `ssh.system_client` | Whether a host may connect through the system's `ssh`. Off unless set; no session uses it yet |

A configuration can't loosen a policy. See [the policy reference](policy-reference.md).

## Known limitations

- Only the first CertificateFile is used. It must name an OpenSSH user certificate for a configured identity. Stored certificate text also works. A missing certificate or mismatched key never causes that key to be offered without its certificate.
- Unix-socket forwards are kept, not used.
- `%` tokens and `${NAME}` in a key's path are filled in when reading from this computer. A chosen file keeps a `~` path as written, so a token in it is not understood when connecting.
- Host names are not canonicalised through DNS. A final pass is still made, with the name as written.
- Counts and yes/no, number and time values are checked as OpenSSH checks them. Names that grow with OpenSSH, such as algorithms and log levels, are not, since a newer client may know them.
- `%T` and the tokens only `KnownHostsCommand` has are not expanded.
- Shellglow keeps its own list of server keys. `UserKnownHostsFile` is resolved but not read while connecting.
- A confirmed `ProxyCommand` is confirmed once, when its host is imported, not at every connection.
- The optional system SSH client is not connected to sessions.
