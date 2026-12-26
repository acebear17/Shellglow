<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Who can reach what

The accounts, secrets and settings that could change what Shellglow's users install, and who holds each. A change to any of them updates this page in the same pull request.

## People

| Role | Who | Can |
|---|---|---|
| Maintainer | The repository's owner, the only administrator | Merge pull requests, approve a release run, read security reports, change the settings below |
| Contributor | Anyone | Open pull requests from a fork. Their workflow runs get a read-only token and no secrets |

Security reports are visible to administrators only, and to anyone the maintainer adds to a single advisory.

## The code

- **`main`** (ruleset `protect-main`): changed only through a pull request whose checks pass, squash-merged, with a linear history. Nobody can push to it directly, force-push it or delete it.
- **Release tags `v*`** (ruleset `protect-release-tags`): can't be moved, changed or deleted once pushed.
- **Workflows** start with a read-only token, and a job asks for more only where it needs it (below). Workflows can't approve pull requests.
- **Actions** are pinned to commits, and Dependabot proposes their updates once a month. Container images are pinned to digests.

## Secrets and what may write

| What | Where | Used by |
|---|---|---|
| Release signing key (`SHELLGLOW_RELEASE_SIGNING_KEY`, Ed25519 private key) | Secret of the `release` environment, which needs the maintainer's approval for each run | The release workflow's `sign` job |
| Release public key (`SHELLGLOW_RELEASE_KEY`) | Repository variable, public | Every build, which trusts only it (ADR 0019) |
| Writing releases and attestations (`contents`, `id-token` and `attestations: write`) | Job token | The release workflow's `publish` job, in the `release` environment |
| Writing CI images to GitHub's container registry (`packages: write`) | Workflow token | `ci-images.yml` |
| Adding findings to code scanning and publishing the score (`security-events` and `id-token: write`) | Job token | `scorecard.yml` |

No other secret is stored in the repository or its environments.

## What GitHub checks

- Private vulnerability reporting is on.
- Secret scanning and push protection are on.
- Dependabot security updates are on. The app's own dependencies are updated by hand, and `cargo deny` checks them on every pull request, every night, and before a release is built.
- CodeQL scans the code.

## Outside services

- **CodeRabbit** reviews pull requests and comments on them. Only the maintainer merges.
- **GitHub** hosts the code, CI, releases and the update feed. Someone with both the maintainer's GitHub account and the signing key could publish an update: see [handling-reports.md](handling-reports.md#the-release-signing-key).
