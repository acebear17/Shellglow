# The AUR packages

This page is for the maintainer. Shellglow has two packages for the [Arch User Repository](https://aur.archlinux.org) (AUR), and `.github/workflows/aur.yml` brings both to each new stable release.

| Package | Holds | Its recipe |
|---|---|---|
| `shellglow-bin` | the programs of the release, byte for byte, from its `.rpm` | `packaging/aur/PKGBUILD-bin.in` |
| `shellglow` | the same version, compiled on the person's computer | `packaging/arch/PKGBUILD` of the release's tag |

Only one of the two can be installed: `shellglow-bin` provides `shellglow` and conflicts with it.

**Nothing is published until [ADR 0069](../adr/0069-shellglow-in-the-arch-user-repository.md) is accepted and [the setup](#setup-once) is done.** Until then the workflow only builds and checks.

## What a run does

1. **`prepare`** takes the newest stable release, never a draft or a pre-release. It checks the signature of `SHA256SUMS` with the release key, that the `.rpm` files and the `PKGBUILD` are the ones listed, and that the source archive holds exactly the files of the tag's commit, whatever the archive says of itself. From these it writes both recipes with their SHA-256, and `makepkg` writes `.SRCINFO`.
2. **`build`** builds each package in a clean chroot with Arch's own `devtools`, runs `namcap`, and compares the licence and notice texts and the programs with the release's: all of them, and no others. Then it installs the package on a system with nothing but `pacman` and starts it.
3. **`publish`** waits for your approval, looks again whether it is the same release and the same recipe, and sends it to the AUR. It is the only job with the key, and it runs nothing of what was built.

**What may be published**: a release that GitHub can't change any more, with the licence, `THIRD-PARTY-NOTICES.txt` and the texts of the fonts. 0.3.1 has no `THIRD-PARTY-NOTICES.txt`, so it is only for trials.

**What it doesn't replace**: a change somebody made in the AUR in between. Each of its commits there names the recipe's content (`Recipe-SHA256`). Another file, a link, or a changed line stops it before it writes. This finds changes nobody meant to hide. It doesn't prove who wrote a commit: somebody else who may write to the package can work the line out again. It looks when it is about to publish; a run with nothing to publish doesn't read the files.

**A changed recipe needs a higher *pkgrel*.** With the number the AUR has already, a run says that the AUR has it, publishes nothing and ends without an error.

It starts:

- **every three hours**, once `AUR_PUBLISH` and `AUR_SCHEDULE` are both `true`. It stops in `prepare` when the AUR has the release already;
- **by hand**: Actions > aur > Run workflow. Without *Publish* it is a trial, which needs no key and publishes nothing. With it, `AUR_PUBLISH` has to be `true`;
- **on a pull request** that changes it, as a trial with the last release.

`release.yml` doesn't start it, and a problem here never holds a release up.

## Setup, once

1. **An AUR account**, at <https://aur.archlinux.org/register>. Its name is shown as the maintainer of both packages.
2. **A key of its own**, without a passphrase, used for nothing else:

   ```bash
   ssh-keygen -t ed25519 -N '' -C 'Shellglow releases' -f aur
   ```

   Add the content of `aur.pub` under *My Account* in the AUR.
3. **The environment `aur`** in GitHub (Settings > Environments):
   - Deployment branches: *Selected branches*, only `main`.
   - Secret `AUR_SSH_PRIVATE_KEY`: the whole file `aur`, with its first and last line. Then delete the file.
   - Required reviewers: you. Each publication then waits for you.
   - Untick *Allow administrators to bypass configured protection rules*.

   The workflow asks GitHub for these rules and publishes nothing while one is missing. A trial says what is missing.
4. **Look at both names** in the AUR: <https://aur.archlinux.org/packages?K=shellglow>. If somebody else has one, stop here: the AUR refuses the push, and the name has to be settled with them.
5. **A trial**: run the workflow without *Publish*, with a release that has `THIRD-PARTY-NOTICES.txt`, and read the recipes in the log of `prepare`.
6. **Allow publishing**: set the repository variable `AUR_PUBLISH` to `true` (Settings > Secrets and variables > Actions > Variables). This starts nothing.
7. **The first publication**: run it with *Publish* and *Allow a package's first publication*. This takes the names.
8. **From then on by itself**, if you want that: set the variable `AUR_SCHEDULE` to `true`. Each publication still waits for you.

The recipes carry Shellglow's own licence, GPL-3.0-only. Arch asks for 0BSD before a recipe can move to its official repositories, which would be a decision of its own.

The AUR holds the maintainer responsible for what a workflow sends. Turn on notifications for both packages, and answer comments there.

## When something fails

- **A run failed halfway**: *Re-run failed jobs*, or wait for the next one. What is in the AUR already is left alone. The two packages are sent one after the other, so for a while one can be newer than the other.
- **The first publication sent only one package**: *Re-run failed jobs*, or look at the other name again and run it by hand with *Publish*, that package and *Allow a package's first publication*. A scheduled run never takes a name, so it won't repair this.
- **Only `shellglow` doesn't build**: neither package is published, and each scheduled run tries again. Set `AUR_SCHEDULE` to `false` until it is fixed, and publish `shellglow-bin` alone by hand.
- **A recipe is wrong, the release is fine**: the fix gets a number of its own, *pkgrel*, one higher than in the AUR.
  - `shellglow-bin`: change `packaging/aur/PKGBUILD-bin.in`.
  - `shellglow`: copy the release's `PKGBUILD` to `packaging/aur/repairs/`, name it after the release (`PKGBUILD-0.4.0`) and fix it there. Leave `sha256sums=('SKIP')` as it was released. It stays right when `main` has gone on to the next version. Fix `packaging/arch/PKGBUILD` too if the next release needs it.

  Try it by hand on the branch with that *pkgrel* and without *Publish*. After the merge, run it on `main` with *Publish*.
- **"nothing goes back"**: the AUR has a newer version than the newest stable release. The workflow never lowers it.
- **"look at it by hand"**: the AUR holds something this workflow didn't write. Clone the package from the AUR and read the last commits. Bring what should stay into this repository. Then give the package back its last commit by the workflow, `<commit>`, and the next run goes on from there:

  ```bash
  git rm -r --quiet . && git checkout <commit> -- . && git commit -C <commit> && git push
  ```

- **"doesn't hold the files of the tag's commit"**: publish nothing. Compare the archive with the tag first. An `export-ignore` or `export-subst` in `.gitattributes` would do this too.
- **The sum of the source archive differs from what is published**: GitHub makes that archive on request and may one day pack it differently. Compare its content with the tag, then publish with a higher *pkgrel*.
- **"Host key verification failed"**: the server isn't the one in `packaging/aur/known_hosts`. Publish nothing. Only when Arch announces a new key, compare the fingerprint with the one on the AUR's home page and change the file in a pull request.
- **To stop**: set `AUR_PUBLISH` to anything but `true`. No run started after that publishes. One that runs already may not see it: **cancel it** under Actions, or reject it where it waits for your approval.
- **The key may have leaked**: remove it from the AUR account first, as that stops every use of it. Then cancel what runs, delete the secret, and look at the last commits of both packages.

## Trying it

Run the workflow by hand without *Publish*: on any branch, it needs no key.

Making the recipes needs only Python, Git and the GitHub CLI, and Docker for `.SRCINFO`:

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

**Don't build the packages on your own computer.** `packaging/aur/run.sh` starts a privileged container, and what runs in it can do anything to the computer around it. It refuses unless `CI=true`, which is for GitHub's machines and for a virtual machine you throw away.

The Arch Linux image is pinned in `packaging/aur/image`, which says how to renew it.

The recipes name `aarch64` too, for Arch Linux ARM. Those are checked as text and by their sums, but built and started on `x86_64` only.
