# Security

## Supported versions

Only the latest release gets security fixes. Shellglow updates itself, so the fix reaches you through the normal update.

## Reporting a vulnerability

Please don't open a public issue for a security problem. Report it privately instead:

1. Open the repository's [**Security** tab](https://github.com/acebear17/Shellglow/security).
2. Choose **Report a vulnerability**.
3. Say what is affected, how to reproduce it, and what someone could do with it. The Shellglow version and your operating system help.

You'll get an answer in the same report. Once a fix is released, the advisory is published with it, and you're credited unless you'd rather not be.

## What counts

Anything that lets someone get around what Shellglow promises, for example:

- reading the vault or a saved password without the master password, PIN or recovery code;
- an AI program doing something its rules don't allow, or without the question it should have asked;
- an update that isn't signed with the release key being installed;
- a changed host key being accepted without warning;
- a remote desktop's changed certificate being accepted without warning, or an unencrypted remote desktop shown as encrypted;
- one of the built-in servers being reachable or usable in a way its settings don't allow;
- a file from a server running on this computer without being asked to.

A problem in a dependency is welcome too, if it affects Shellglow.

What Shellglow protects, from whom, and what it leaves open is in the [threat model](docs/threat-model.md).
