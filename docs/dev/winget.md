<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Shellglow in winget

How a release reaches winget's catalog, [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs). [ADR 0034](../adr/0034-branded-windows-installers.md), items 22 and 24 to 27, describes it.

The first release `winget.yml` can send is 0.4.0: up to 0.3.1 there was a separate installer for each scope.

## What happens

`winget.yml` looks four times a day for the newest full release.

| Job | Does | Credential |
|---|---|---|
| `plan` | Picks the release and asks winget-pkgs whether it has it, or a pull request for it (`scripts/release/winget.py`). A run that is to send stops here unless the `winget` environment asks a person and is for `main` alone | the run's own, reading only |
| `manifests` | Takes the release's own `winget-manifests.zip` and its installers, checked against the signed `SHA256SUMS` (`scripts/release/published.sh`). Makes the manifests again from those installers, with the `packaging/winget/make.ps1` of the commit `release.yml` attested them for, and stops if the two differ in anything they say. Runs `winget validate`. The jobs after it refuse any manifests but these, by their SHA-256 | the same |
| `check` | On x64 and on ARM64, winget itself installs, updates from the release before, and removes Shellglow with them (`packaging/winget/check.ps1`). Every installer it runs was checked against its release's signed list | the same |
| `submit` | Waits for the `winget` environment gate, asks again whether that gate is there and whether the release is still to be sent, and opens the pull request with wingetcreate | the `winget` environment's token |
| `confirm` | Reads the three files of that one pull request, whole and at its commit, and compares all they say with what was checked. It has to be ours, for the catalog's main branch, and add nothing else | the run's own, reading only |

It looks by itself because nothing can tell it. `release.yml` publishes with the repository's own token, and GitHub starts no workflow for what that token does, so `on: release` would never run. See [Sending sooner](#sending-sooner).

**What is never sent:** a draft, a pre-release, a release GitHub doesn't mark immutable, one before 0.4.0, one without an installer for each processor, one older than the newest release or than the catalog's newest, one that is there already, or one whose manifests don't name Microsoft's runtime (see [Dependencies](#dependencies)). Each has a test in `scripts/release/test_winget.py`.

**Idempotent runs.** Re-running a failed run or starting a new run stops if the version or a pull request for it is already present. Whether it is there is decided by the files of a pull request, not by its title, and in whatever capitals the folder is written: winget-pkgs has some folders in two spellings. `winget.py` combines matching pull requests that name Shellglow or come from our fork (covering closed and merged ones) with a scan of every open pull request in winget-pkgs, which takes fifteen to twenty minutes, whenever the version is not yet in the catalog. A search of more than one page is read twice, and both readings have to give the same pull requests. When `WINGET_SUBMITTER` is set, `plan` queries `<submitter>/winget-pkgs` for matching branches and fails with an unanswered error if that fork repository does not exist. `submit` runs that check again after the environment gate.

**Only a whole list counts.** Reading all open pull requests takes some minutes, and meanwhile others are opened, changed, closed and reopened. GitHub counts the open ones at the start and at the end, and both numbers have to be exactly those the run listed, allowing for those GitHub says were closed or reopened. At the end, the run reads again each one that changed since the start, also if it had read it before. The files of each have to be as many as GitHub counts; otherwise the run looks at what is in Shellglow's folder at that pull request's commit. If the numbers differ after three tries, or one about Shellglow was closed or merged meanwhile, the run stops and sends nothing.

Three cases are left:

- Someone can open one after the last look, which is at the end of that list, and before ours, leaving two open pull requests for the same version in winget-pkgs.
- One that was closed without merging and names Shellglow nowhere in its title, text or comments isn't found, so it doesn't stop ours.
- One that names Shellglow nowhere either and is merged after the run read the catalog's folder, and before it lists the open pull requests, is in neither.

A run that finds a pull request open sends nothing and compares it with what was checked, so a failed `confirm` isn't passed over: each look fails until the pull request is right, closed or merged. That is for the newest release only; checking an older release requires passing its `version` input.

If winget-pkgs closed the pull request without merging it, scheduled runs do not resubmit it; overriding that check requires the `again` input.

**When `confirm` fails,** the pull request is already public in winget-pkgs and either differs from the verified manifests, targets the wrong repository or branch, adds unexpected files, or does not match `WINGET_SUBMITTER`. The run log lists the exact differences.

**One at a time.** Submission runs share the `winget-submit` concurrency group without `cancel-in-progress`, so a run waiting on the `winget` environment gate queues the next one and GitHub retains at most one queued run.

**Switching it off.** When `WINGET_SUBMIT` is anything but `true`, in small letters or capitals, no run started after that sends. One that has started may not see the change, also while it waits at the gate or when it is started again: it has to be cancelled or rejected.

## Try it without sending

- **A published release:** a `workflow_dispatch` dry run (default `submit: false`) uses the workflow's read-only token, does not submit a package, and reports in the `plan` summary whether the release would be submitted. When `manifests` passes verification, it uploads the `winget-manifests` artifact and `check` runs against it; currently generated manifests fail verification because they omit the runtime dependency (see [Dependencies](#dependencies)).
- **A change to the manifests:** a pull request that touches them runs `trial`. It builds the installer from its real source around made-up programs, so it takes minutes, and updates from 0.3.1 as published. It then does the same with a copy of the manifests that names Microsoft's C++ runtime (see [Dependencies](#dependencies)).
- **On your computer,** nothing is installed by:

  ```powershell
  python scripts/release/winget.py plan
  ./packaging/winget/make.ps1 -Version 0.4.0 -Dist <folder with the MSIs> -Out manifests
  winget validate --manifest manifests
  ```

`check.ps1` installs and removes Shellglow and Microsoft's runtime, so it refuses to run anywhere but on a machine GitHub hosts and throws away.

## What the manifests say

| | |
|---|---|
| Identifier | `Shellglow.Shellglow`, for good: winget knows the package by it |
| Processors | x64 and ARM64, as each MSI says of itself |
| Addresses | `releases/download/v<version>/…`, on an immutable release, so never `latest` |
| ProductCode | read from each MSI; a new one with each version |
| UpgradeCode | `{3F1E9B52-8C47-4F0A-B2D6-6A9E0C1D4B85}`, and `{7D0C5F0E-6A5B-4D5E-9A0C-5E1D6C8B7A31}` of the installer for everyone up to 0.3.1. `make.ps1` refuses an MSI without them |
| Publisher and name | `Shellglow contributors` and `Shellglow`, as in the MSI. winget also matches installed copies by these, so a changed one is refused |

### Scopes

The installer is for one person unless told otherwise, and so is `winget install Shellglow.Shellglow`. `--scope machine` installs for everyone.

**Updating a copy for everyone needs `--scope machine`:** `winget upgrade Shellglow.Shellglow --scope machine`. Windows lists every copy an MSI installs under `HKEY_LOCAL_MACHINE`, the ones for one person too. So winget takes them all for copies for everyone and can't choose. Each processor therefore has three entries, in this order:

1. `user`, for a new install and for `--scope user`;
2. one without a scope, which installs for one person. It is what `winget upgrade` takes, and it updates those copies;
3. `machine`, for `--scope machine`.

Without `--scope machine`, a copy for everyone stays as it is: the installer refuses to put a second copy beside it, and winget reports that the installer failed (1603). The same happens with `winget upgrade --all`. To do better, the installer would have to find the scope by itself in a silent update, which is a decision for ADR 0034.

winget refuses a second entry for the same processor when one has no scope, unless its type differs. So the middle one says `msi` and the others `wix`. Both are true.

### Dependencies

Shellglow's programs need Microsoft's Visual C++ runtime, and winget shows no installer pages, so submitted manifests are required to declare the runtime dependency for each architecture (`Microsoft.VCRedist.2015+.x64` or `.arm64`, with a minimum version). `winget.py` enforces this rule in `verify` and refuses any manifest entry that omits it. Currently, `make.ps1` does not yet emit `Dependencies` entries, so `verify` rejects manifests generated by `make.ps1` until runtime dependency emission is added. `check.ps1` already supports verifying that dependency:

- winget looks for a dependency only in the catalog the package is from. So the test catalog also has each package the manifests name, as winget-pkgs has it that day, and winget downloads it from Microsoft.
- When they name the runtime, `check.ps1` also takes it away and has winget install and update Shellglow without it: winget has to bring it first, and leave it there when Shellglow goes. It does the same with an older runtime, pinned with its SHA-256, which winget has to update. If that one isn't older than what the manifests ask for, the check fails and doesn't skip.
- `confirm` compares the dependencies in the pull request too.
- Until `make.ps1` names it, the first step of `trial` is given `-NoRuntimeYet`, which leaves these cases out and says so. A real release is never checked with it.

**`--scope user` can't bring the runtime.** winget asks a dependency for the same scope, and Microsoft's installs only for everyone. On a computer without it, `winget install Shellglow.Shellglow --scope user` stops with `0x8A150104` and installs nothing. Without `--scope` it works, and Shellglow is still installed for one person. An organisation's own catalog must have the runtime as well.

## Sending sooner

A release waits for the next look, often longer than the six hours between two: GitHub starts scheduled runs late, and may leave one out. To start at once, `release.yml` can start the workflow itself after `publish`: starting a workflow is the one thing GitHub lets a run's own token do that starts another. That file is shared, so this is a proposal and not part of it:

```yaml
  winget:
    if: vars.WINGET_SUBMIT == 'true' && !contains(github.ref_name, '-')
    needs: publish
    runs-on: ubuntu-24.04
    timeout-minutes: 5
    continue-on-error: true
    permissions: { actions: write }
    steps:
      - run: gh workflow run winget.yml --repo "$GITHUB_REPOSITORY" --ref main -f version="${GITHUB_REF_NAME#v}" -f submit=true
        env: { GH_TOKEN: "${{ github.token }}" }
```

A failure in winget then never makes a release look failed, and the token still isn't in `release.yml`.

## Why wingetcreate, and only to send

| | First submission | Two scopes from one MSI | Kept by | Token |
|---|---|---|---|---|
| **wingetcreate `submit`** (chosen) | yes, any manifest | as we write it | Microsoft; signed | classic, `public_repo` |
| wingetcreate `new`, `update` | `new` asks questions, so not in CI; `update` needs the package to be there | takes the entries over from the last version | Microsoft | the same |
| [WinGet Releaser](https://github.com/vedantmgoyal9/winget-releaser), an action around [Komac](https://github.com/russellbanks/Komac) | no: a version must be there | takes them over from the last version | one volunteer each | classic, `public_repo`, and `workflow` advised |
| YamlCreate, in winget-pkgs | yes, by hand | by hand | winget-pkgs' moderators | none of its own |
| Our own calls to GitHub | yes | as we write it | us | the same |

`make.ps1` was already there: each release has carried its manifests since before this workflow. It gives the first version and every later one the same way, from the MSI and not from what the catalog said last, and the result can be tried before anyone has a credential. What it can't do is fork, branch and open the pull request, and there Microsoft's own tool is the one its catalog expects. It is pinned with its SHA-256. It writes the manifests again before it sends them, which is why `confirm` compares the pull request with what was checked. Note that `wingetcreate` sends Microsoft usage data from the CI machine; nothing in Shellglow does.
