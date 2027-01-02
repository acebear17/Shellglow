# The AUR packages

This page is for whoever works on the packages. Shellglow has two for the [Arch User Repository](https://aur.archlinux.org) (AUR), and `.github/workflows/aur.yml` brings both to each new stable release.

| Package | Holds | Its recipe |
|---|---|---|
| `shellglow-bin` | the programs of the release, byte for byte, from its `.rpm` | `packaging/aur/PKGBUILD-bin.in` |
| `shellglow` | the same version, compiled on the person's computer | `packaging/arch/PKGBUILD` of the release's tag |

Only one of the two can be installed: `shellglow-bin` provides `shellglow` and conflicts with it. The recipes carry Shellglow's own licence, GPL-3.0-only, and name `packages@shellglow.dev` as the maintainer's address.

**Publishing is off** until the maintainer has turned it on with the variable `AUR_PUBLISH`, and a run refuses to publish unless the environment `aur` has a reviewer, is for `main` alone and has rules that administrators can't skip ([ADR 0017](../adr/0017-linux-x11-first-and-desktop-integration.md), items 18 and 19). A trial only prints "nothing could be published now" with the reason and goes on, which is harmless. What was decided, and why, is in items 14 to 24 there.

## What a run does

1. **`prepare`** takes the newest stable release, never a draft or a pre-release. It checks the signature of `SHA256SUMS` with the release key, that the `.rpm` files and the `PKGBUILD` are the ones listed, and that the source archive holds exactly the files of the tag's commit, whatever the archive says of itself. From these it writes both recipes with their SHA-256, and `makepkg` writes `.SRCINFO`.
2. **`build`** builds each package in a clean chroot with Arch's own `devtools`, runs `namcap`, and compares the licence and notice texts and the programs with the release's: all of them, and no others. Then it installs the package on a system with nothing but `pacman` and starts it.
3. **`publish`** waits for the reviewer's approval, looks again whether it is the same release and the same recipe, and sends it to the AUR. It is the only job with the AUR's key, the environment's secret `AUR_SSH_PRIVATE_KEY`, and it runs nothing of what was built.

**What may be published**: a release that GitHub can't change any more, with the licence, `THIRD-PARTY-NOTICES.txt` and the texts of the fonts. 0.3.1 has no `THIRD-PARTY-NOTICES.txt`, so it is only for trials.

**What it doesn't replace**: a change somebody made in the AUR in between. Each of its commits there names the recipe's content (`Recipe-SHA256`). Another file, a link, or a changed line stops it before it writes. This finds changes nobody meant to hide. It doesn't prove who wrote a commit: somebody else who may write to the package can work the line out again. It looks when it is about to publish; a run with nothing to publish doesn't read the files.

**A changed recipe needs a higher *pkgrel*.** With the number the AUR has already, a run says that the AUR has it, publishes nothing and ends without an error.

It starts:

- **every three hours**, once `AUR_PUBLISH` and `AUR_SCHEDULE` are both `true`. GitHub often starts it later than that and may leave runs out. It stops in `prepare` when the AUR has the release already;
- **by hand**, with write access to the repository: Actions > aur > Run workflow. Without *Publish* it is a trial, which needs no key and publishes nothing. With it, `AUR_PUBLISH` has to be `true`;
- **on a pull request** that changes it, as a trial with the last release and *pkgrel* 1.

`release.yml` doesn't start it, and a problem here never holds a release up.

**A package's first publication is started by hand**, with *Allow a package's first publication*, and never by the schedule, as it takes the name in the AUR.

## When something fails

- **A run failed halfway**: *Re-run failed jobs*, or start it again by hand with the same choices. What is in the AUR already is left alone. Waiting only helps with an ordinary new release while the schedule is on: a scheduled run always uses *pkgrel* 1 and never makes a first publication. The two packages are sent one after the other, so for a while one can be newer than the other.
- **Only `shellglow` doesn't build**: neither package is published, and each scheduled run tries again. Until it is fixed, `shellglow-bin` can be published alone, by hand.
- **A recipe is wrong, the release is fine**: the fix gets a number of its own, *pkgrel*, one higher than in the AUR.
  - `shellglow-bin`: change `packaging/aur/PKGBUILD-bin.in`.
  - `shellglow`: copy the release's `PKGBUILD` to `packaging/aur/repairs/`, name it after the release (`PKGBUILD-0.4.0`) and fix it there. Leave `sha256sums=('SKIP')` as it was released. It stays right when `main` has gone on to the next version. Fix `packaging/arch/PKGBUILD` too if the next release needs it.

  Try it by hand on the branch, for that package alone, with that *pkgrel* and without *Publish*. After the merge, run it the same way on `main`, with *Publish*. A pull request's trial doesn't read `repairs/`; [Trying it](#trying-it) says how to make its recipe without write access.
- **"nothing goes back"**: the AUR has a newer version than the newest stable release. The workflow never lowers it.
- **"look at it by hand"**: the AUR holds something this workflow didn't write. Clone the package from the AUR and read the last commits. Bring what should stay into this repository. Then give the package back its last commit by the workflow, `<commit>`, and the next run goes on from there. The push needs write access to the package in the AUR:

  ```bash
  git rm -r --quiet . && git checkout <commit> -- . && git commit -C <commit> && git push
  ```

  If `git commit` says "nothing to commit", that content is back already, but not the workflow's commit: run the line again with `git commit --allow-empty`.

- **"doesn't hold the files of the tag's commit"**: publish nothing. Compare the archive with the tag first. An `export-ignore` or `export-subst` in `.gitattributes` would do this too.
- **The sum of the source archive differs from what is published**: GitHub makes that archive on request and may one day pack it differently. Compare its content with the tag, then publish `shellglow` with a higher *pkgrel*. That needs a copy of its recipe in `packaging/aur/repairs/`, even an unchanged one.
- **"Host key verification failed"**: the server isn't the one in `packaging/aur/known_hosts`. Publish nothing. Only when Arch announces a new key, compare the fingerprint with the one on the AUR's home page and change the file in a pull request.

## Trying it

Run the workflow by hand without *Publish*. That needs write access to the repository, but no key, and works on any branch.

Making the recipes needs only Python, Git, the GitHub CLI, `jq` and `curl`, and Docker for `.SRCINFO`:

```bash
python3 scripts/release/aur.py select --save release.json
tag=$(jq -r .tag release.json)
mkdir files
gh release download "$tag" --repo acebear17/Shellglow --dir files --pattern 'SHA256SUMS*'
curl -fL -o files/source.tar.gz "https://github.com/acebear17/Shellglow/archive/$tag.tar.gz"
python3 scripts/release/aur.py render --release release.json --files files --out recipes --tree tree --trial --unsigned
bash packaging/aur/srcinfo.sh recipes/shellglow recipes/shellglow-bin
python3 scripts/release/aur.py check --version "${tag#v}" recipes/shellglow recipes/shellglow-bin
```

For a packaging fix, for example, add `--package shellglow --pkgrel 2` to `render` and `--pkgrel 2` to `check`, and name only that package's folder.

**Don't build the packages on your own computer.** `packaging/aur/run.sh` starts a privileged container, and what runs in it can do anything to the computer around it. It refuses unless `CI=true`, which is for GitHub's machines and for a virtual machine you throw away.

The Arch Linux image is pinned in `packaging/aur/image`, which says how to renew it.

The recipes name `aarch64` too, for Arch Linux ARM. Those are checked as text and by their sums, but built and started on `x86_64` only.
