<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Handling security reports and incidents

How the maintainers handle a report sent through [SECURITY.md](../../SECURITY.md), and what they do when the project itself is attacked. Who can reach what is in [access.md](access.md).

## A report

Reports arrive as private advisories in the repository's **Security** tab. Everything about one stays in that advisory and its private fork until the fix is released: no public issue, pull request, commit message or chat names the problem.

1. **Answer within 7 days.** Thank the reporter, and say who is handling it and what happens next.
2. **Reproduce it** on the latest release and on `main`. If it doesn't reproduce, ask the reporter for what's missing before closing it.
3. **Decide how serious it is.** Score it with the advisory's CVSS calculator, then ask which promise in SECURITY.md's *What counts* it breaks:
   - **Critical or high:** secrets read without unlocking, code run from a server, an unsigned update installed, AI rules bypassed without a question. Fixed before other work, in a release of its own.
   - **Medium:** needs an unusual setting, a rare setup or something the person does. Fixed in the next release.
   - **Low:** hardening. Can be fixed in the open once it's clear it can't be used.

   Tell the reporter the result and the plan.
4. **Fix it in the advisory's private fork.** Write the failing test first, as for any change. The fix gets the same checks as any pull request. Ask the reporter to try it.
5. **Request a CVE** from the advisory when the problem is medium or above.
6. **Release.** Merge the fix, run the trial release, tag, and publish the advisory with the release. The release notes say what was fixed in plain words and link the advisory. Credit the reporter unless they declined.
7. **Tell others affected.** When a distribution's package or a project that builds on Shellglow is affected too, tell its maintainers privately before the release, with the date.
8. **Look back.** Ask whether a test, a CI check or a rule would have caught it, and add it.

If the problem is in a dependency, report it to that project privately first. Then follow the same steps for Shellglow: upgrade, or work around it until the dependency has a fix.

## An incident

An incident is an attack on the project rather than a bug in the app: a stolen account, token or key; a release, package or CI image the project didn't make; a dependency that turns out to be malicious; malware passed off as Shellglow.

1. **Stop it.** Revoke what was exposed first (tokens, keys, sessions), then work out how it happened.
2. **Find out what it reached.** Read the account's and the repository's security logs, the workflow runs, and the releases and their attestations (`gh attestation verify`).
3. **Fix the cause**, and remove what the attacker added: releases, tags, packages, workflow changes, collaborators, keys.
4. **Tell people.** Publish an advisory saying what happened, which versions or downloads are affected, and what users should do. Tell the platforms involved (GitHub, distributions, winget) when they need to act.
5. **Report it where the law requires.** Check whether the maintainer's country requires the incident to be reported, and report it.
6. **Look back,** as for a report.

## The release signing key

Every build trusts one Ed25519 public key, compiled in (ADR 0019). The private key is the `SHELLGLOW_RELEASE_SIGNING_KEY` secret of the `release` environment.

The key alone can't push an update: the app only reads releases from this repository. An attacker needs both the key and a way to publish a release here. Either one leaking is an incident.

If the private key leaks:

1. Make a new key pair (the commands are in ADR 0019), and set the secret and the `SHELLGLOW_RELEASE_KEY` variable to it.
2. Publish one more release **built with the new public key and signed with the old private key**. Installed copies accept it because of the old key, and trust only the new key from then on. The release workflow refuses to sign with a key the app wasn't built to trust, so this one release needs a pull request that signs with the old key (kept as a second secret) and checks the signature against it. Revert it afterwards.
3. Publish an advisory: which releases to trust, and that anyone who installed a file from outside the app since the leak should check it against that release's `SHA256SUMS` and attestation.

If the GitHub account or the repository was taken over as well, a release signed with the old key can't be trusted either. The advisory tells people to download the latest release by hand and check its attestation before installing it. A second key kept offline would let installed copies move to a new key without trusting the old one. It is on the [roadmap](../../ROADMAP.md).
