# Security

## Supported versions

Only the latest release gets security fixes. Shellglow offers each update itself (on a Mac it downloads and checks the new disk image, and you drag the app in), so the fix reaches you through the normal update.

## Reporting a vulnerability

Please don't open a public issue for a security problem. Report it privately instead:

1. Open the repository's [**Security** tab](https://github.com/acebear17/Shellglow/security).
2. Choose **Report a vulnerability**.
3. Say what is affected, how to reproduce it, and what someone could do with it. The Shellglow version and your operating system help. A proof of concept, or the cause if you found it, helps more.

## What happens next

- **A first answer within 7 days**, in the same report: whether it reproduces, and what happens next.
- **The fix.** Serious problems are fixed before other work, in a release of their own when needed. You're kept up to date in the report and asked to try the fix before it ships.
- **The advisory** is published with the release that fixes it, with a CVE when the problem warrants one. You're credited unless you'd rather not be.

How the project handles a report is in [docs/security/handling-reports.md](docs/security/handling-reports.md).

## What we ask

- Keep the problem private until the fix is released, or for 90 days after your report, whichever comes first. If a fix needs longer, we'll say why and agree a new date with you.
- Test only on computers, servers and accounts that are yours or that you're allowed to test.
- Don't read, change or delete other people's data, and stop once you've shown the problem.

## Good-faith research

We won't take legal action, or ask anyone else to, over research that follows the points above and is reported here first. If you aren't sure whether something is allowed, ask in a report before you try it.

## Rewards

Shellglow has no bug bounty and pays no rewards. You're credited in the advisory and the release notes.

## What counts

Anything that lets someone get around what Shellglow promises, for example:

- reading the vault or a saved password without the master password, PIN or recovery code;
- an AI program doing something its rules don't allow, or without the question it should have asked, or typing into a terminal it wasn't given;
- an update that isn't signed with the release key being installed;
- a changed host key being accepted without warning;
- a remote desktop's changed certificate being accepted without warning, or an unencrypted remote desktop shown as encrypted;
- one of the built-in servers being reachable or usable in a way its settings don't allow;
- a file from a server running on this computer without being asked to.

A problem in a dependency is welcome too, if it affects Shellglow.

What Shellglow protects, from whom, and what it leaves open is in the [threat model](docs/threat-model.md).
