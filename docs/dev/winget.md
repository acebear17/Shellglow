<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Shellglow in winget

How a release reaches winget's catalog, [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs), and what the maintainer sets up once. The decision is in [ADR 0034](../adr/0034-branded-windows-installers.md), items 22 and 24 to 27.

**Not set up yet.** Nothing has been sent, and `winget.yml` sends nothing until the steps under [Set it up](#set-it-up) are done. The first release it can send is 0.4.0: up to 0.3.1 there was an installer for each scope.

## What happens

`winget.yml` looks four times a day for the newest full release.

| Job | Does | Credential |
|---|---|---|
| `plan` | Picks the release and asks winget-pkgs whether it has it, or a pull request for it (`scripts/release/winget.py`) | the run's own, reading only |
| `manifests` | Takes the release's own `winget-manifests.zip` and its installers, checked against the signed `SHA256SUMS` (`scripts/release/published.sh`). Makes the manifests again from those installers (`packaging/winget/make.ps1`) and stops if the two differ in anything they say. Runs `winget validate` | the same |
| `check` | On x64 and on ARM64, winget itself installs, updates from the release before, and removes Shellglow with them (`packaging/winget/check.ps1`). Every installer it runs was checked against its release's signed list | the same |
| `submit` | Waits for a maintainer's approval, asks again whether it is still needed, and opens the pull request with wingetcreate | the `winget` environment's token |
| `confirm` | Reads the three files of that one pull request, whole and at its commit, and compares all they say with what was checked. It has to be ours, for the catalog's main branch, and add nothing else | the run's own, reading only |

It looks by itself because nothing can tell it. `release.yml` publishes with the repository's own token, and GitHub starts no workflow for what that token does, so `on: release` would never run. See [Sending sooner](#sending-sooner).

**What is never sent:** a draft, a pre-release, a release GitHub doesn't mark immutable, one before 0.4.0, one without an installer for each processor, one older than the catalog's newest, one that is there already, or one whose manifests don't name Microsoft's runtime (see [Dependencies](#dependencies)). Each has a test in `scripts/release/test_winget.py`.

**Trying again is safe.** Run the failed run again, or start a new one: it stops at what is already there. Whether it is there is decided by the files of a pull request, not by its title. `winget.py` first looks at the pull requests that name Shellglow and at those from our fork. If they give no reason to stop, it reads the files of every open pull request in winget-pkgs, which takes fifteen to twenty minutes, before it says that a release is to be sent. `submit` does that again after the approval.

**Only a whole list counts.** Reading all open pull requests takes some minutes, and meanwhile others are opened, changed, closed and reopened. GitHub counts the open ones at the start and at the end, and both numbers have to be exactly those the run listed, allowing for those GitHub says were closed or reopened. At the end, the run reads again each one that changed since the start, also if it had read it before. The files of each have to be as many as GitHub counts; otherwise the run looks at what is in Shellglow's folder at that pull request's commit. If the numbers differ after three tries, or one about Shellglow was closed or merged meanwhile, the run stops and sends nothing. Run it again, or wait for the next look.

Two cases are left:

- Someone can open one after the last look, which is at the end of that list, and before ours. winget-pkgs then has two: close ours.
- One that was closed without merging and names Shellglow nowhere in its title, text or comments isn't found, so it doesn't stop ours.

A run that finds a pull request open sends nothing and compares it with what was checked, so a failed `confirm` isn't passed over: each look fails until the pull request is right, closed or merged. That is for the newest release only. For an older one, run the workflow by hand with its `version`.

If winget-pkgs closed the pull request without merging it, the workflow doesn't send it again by itself. Read why, fix it, then run the workflow by hand with `submit` and `again`.

**When `confirm` fails,** the pull request is public already, and it says something other than what was checked, or isn't ours. Read what differs in the run's log, then:

- **To withdraw it,** close it on GitHub as the account that sent it, with a line that says why. If it was merged already, open an issue or a pull request in winget-pkgs that removes the version. Don't change the files of our release: they can't change.
- **To repair it,** correct its files on its branch as the same account, or close it and run the workflow by hand with `submit` and `again`. The next look compares it again.
- If a winget-pkgs moderator changed it, decide whether the change is right. If it is, it belongs in `make.ps1` for the next release, and `confirm` keeps failing for this one until it is merged.
- If somebody else sent the version, `confirm` says so. Look at it in winget-pkgs before anything else.

**One at a time.** A run that waits for approval holds back the next one, a newer release's too, and GitHub keeps only one more waiting: a third cancels the second. So approve or reject the waiting run before you start another with `submit`.

## Try it without sending

- **A published release:** Actions, **winget**, **Run workflow**, with `submit` left empty. It does everything but `submit`, and needs no credential and no set-up. The manifests are the run's artifact `winget-manifests`. The summary says whether the release would be sent.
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

`make.ps1` names none yet, and **nothing is sent until it does**: `winget.py` refuses manifests in which any of the entries doesn't name the runtime of its own processor. Shellglow's programs need Microsoft's Visual C++ runtime, and winget shows no installer pages, so the manifests are to name it: `Microsoft.VCRedist.2015+.x64` or `.arm64`, with the oldest version that will do. `check.ps1` is ready for that:

- winget looks for a dependency only in the catalog the package is from. So the test catalog also has each package the manifests name, as winget-pkgs has it that day, and winget downloads it from Microsoft.
- When they name the runtime, `check.ps1` also takes it away and has winget install and update Shellglow without it: winget has to bring it first, and leave it there when Shellglow goes. It does the same with an older runtime, pinned with its SHA-256, which winget has to update. If that one isn't older than what the manifests ask for, the check fails and doesn't skip.
- `confirm` compares the dependencies in the pull request too.
- Until `make.ps1` names it, the first step of `trial` is given `-NoRuntimeYet`, which leaves these cases out and says so. A real release is never checked with it.

**`--scope user` can't bring the runtime.** winget asks a dependency for the same scope, and Microsoft's installs only for everyone. On a computer without it, `winget install Shellglow.Shellglow --scope user` stops with `0x8A150104` and installs nothing. Without `--scope` it works, and Shellglow is still installed for one person. An organisation's own catalog must have the runtime as well.

## Set it up

Once, by the maintainer. A release that has the single installer (0.4.0 or later) must be published first.

1. **An account that only does this.** Its token can write to every public repository the account can write to, so use an account that owns nothing else and isn't a member of this repository. Turn on two-factor authentication.
2. **Fork** [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) with that account, and keep the fork's name.
3. **A token** for that account: a *personal access token (classic)* with the scope `public_repo`, nothing else, and an end date. A fine-grained one doesn't work: GitHub doesn't let it open a pull request in a repository its owner isn't a member of, and [wingetcreate doesn't take one](https://github.com/microsoft/winget-create/blob/main/doc/token.md).
4. **An environment** in this repository, Settings, Environments, named `winget`: yourself as a required reviewer, and *Selected branches and tags* with only the branch `main`.
5. **The token as a secret of that environment**, not of the repository: `WINGET_CREATE_GITHUB_TOKEN`.
6. **A dry run** of the published release, as above. Read the manifests.
7. **Whose pull requests they are:** the repository variable `WINGET_SUBMITTER`, the name of that account. Without it nothing is sent.
8. **Switch it on:** the repository variable `WINGET_SUBMIT` set to `true`. The next look, or a run by hand with `submit`, waits for your approval. Approve it.
9. **Follow the first pull request** in winget-pkgs. Microsoft's bot asks the account to accept its contributor licence agreement once. A moderator reads a new package, and may ask for changes there.
10. When it is merged, change what `docs/install/windows.md` says about winget's catalog.

**To stop it,** set `WINGET_SUBMIT` to anything else. **When the token ends,** make a new one and replace the secret. If it leaks, revoke it first, then look at the account's recent activity.

**If wingetcreate says it can't bring the fork up to date,** open the fork on GitHub as that account, choose **Sync fork**, and run the failed job again. A token without the `workflow` scope may not be allowed to do it when winget-pkgs changed its own workflows. We haven't seen this happen. Don't widen the token for it.

GitHub switches a scheduled workflow off after 60 days without activity in a public repository. Actions, **winget**, **Enable workflow** switches it on again.

wingetcreate sends Microsoft usage data from the CI machine. Nothing in Shellglow does.

## Sending sooner

A release waits up to six hours for the next look. To start at once, `release.yml` can start the workflow itself after `publish`: starting a workflow is the one thing GitHub lets a run's own token do that starts another. That file is shared, so this is a proposal and not part of it:

```yaml
  winget:
    if: vars.WINGET_SUBMIT == 'true' && !contains(github.ref_name, '-')
    needs: publish
    runs-on: ubuntu-24.04
    timeout-minutes: 5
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

`make.ps1` was already there: each release has carried its manifests since before this workflow. It gives the first version and every later one the same way, from the MSI and not from what the catalog said last, and the result can be tried before anyone has a credential. What it can't do is fork, branch and open the pull request, and there Microsoft's own tool is the one its catalog expects. It is pinned with its SHA-256. It writes the manifests again before it sends them, which is why `confirm` compares the pull request with what was checked.
