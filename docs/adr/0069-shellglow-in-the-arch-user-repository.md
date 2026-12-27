<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0069 — Shellglow in the Arch User Repository

- **Status:** Proposed
- **Date:** 2026-12-27
- **Relates to:** [ADR 0004](0004-runtime-data-and-enterprise-management.md) M5 (what is published where),
  [ADR 0017](0017-linux-x11-first-and-desktop-integration.md) (Linux packages),
  [ADR 0019](0019-updates-from-github-releases.md) (the signed list of sums). It changes none of them.

## Context

On Arch Linux there is the recipe in a release, the AppImage and the Flatpak. The tools people use there look in the
Arch User Repository (AUR). A package there is a small Git repository with a recipe, which a person's computer runs.
So whoever can write to it can run something on every computer that updates, and sending to it from a workflow gives
this repository a second key that others have to trust, beside the release key.

`.github/workflows/aur.yml` can make, build and check the recipes. It can't publish while this record is Proposed:
nothing it needs for that has been set up.

## Proposed decisions

1. **Two packages.** `shellglow` compiles the release's source with the release's own recipe. `shellglow-bin` holds the
   programs of its `.rpm`, unchanged, because compiling takes long. Only one of them can be installed.
2. **Made only from a published release**, the newest stable one, which GitHub can't change any more. The `.rpm` files
   and the recipe have to be those of the signed `SHA256SUMS`. The source archive isn't in that list, so every file in
   it is compared with the tag's commit.
3. **Only a release with its texts**: the licence, `THIRD-PARTY-NOTICES.txt` and those of the fonts, in the source and
   in both packages. Older releases are for trials.
4. **Nothing is replaced unseen.** Not a newer version, not another content under the same number, and no change made
   in the AUR since the workflow's last commit. That commit names its recipe's SHA-256, which finds a change nobody
   meant to hide. It isn't a signature: another person who may write to the package can work it out again. Who may is
   decided in the AUR.
5. **Two switches, both off.** `AUR_PUBLISH` allows publishing at all, by hand too. `AUR_SCHEDULE` lets the workflow
   look for a new release by itself.
6. **A person approves each publication.** The key is only in the environment `aur`, for `main` alone, with a required
   reviewer whom administrators can't skip. The workflow asks GitHub whether that is so, and refuses otherwise.
7. **The job with the key runs nothing that was built** and nothing of the recipe. The AUR has to prove itself with the
   key Arch announced.
8. **A person starts the first publication** of each package, as it takes the name.
9. **Apart from the release.** The workflow only reads what is out, so it can't hold a release up. `release.yml` doesn't
   call it.
10. **Updates** come as for any AUR package. Shellglow doesn't replace itself there; it says that there is a newer
    version.

## Other options

- **By hand for each release.** No key in GitHub, but sums and `.SRCINFO` are then copied by a person each time.
- **Only `shellglow-bin`.** No long compile in the workflow, but people who want to compile it themselves have to find
  the recipe in the release.
- **Called by `release.yml`** (`workflow_call`) instead of looking every three hours. It would start at once. But a
  called workflow runs on the release's tag, and the environment is for `main` alone, so it could only try, not
  publish, unless release tags were let in too. A failure would also show in the release's own run. Nothing calls it
  today, so it has no such trigger. It is the choice to make together with the schedule in 5.

## Questions for the maintainer

1. Is publishing to the AUR from a workflow wanted at all, and in this way? By a schedule of its own, or called by
   `release.yml`?
2. The recipes carry GPL-3.0-only. Arch recommends 0BSD, and asks for it before a package can move to its official
   repositories. Stay, or change?
3. The recipes name a GitHub address that takes no mail as the maintainer's. Which address should people reach?

If it is accepted, the parts that belong to ADR 0017 can be added there as a dated amendment instead of this record.
