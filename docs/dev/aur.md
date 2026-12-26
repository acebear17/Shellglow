# The AUR packages

This page is for the maintainer. Shellglow has two packages for the [Arch User Repository](https://aur.archlinux.org) (AUR), and `.github/workflows/aur.yml` brings both to each new stable release.

| Package | Holds | Its recipe |
|---|---|---|
| `shellglow-bin` | the programs of the release, byte for byte, from its `.rpm` | `packaging/aur/PKGBUILD-bin.in` |
| `shellglow` | the same version, compiled on the person's computer | `packaging/arch/PKGBUILD` of the release's tag |

Only one of the two can be installed: `shellglow-bin` provides `shellglow` and conflicts with it.

**Nothing is published until [the setup](#setup-once) is done.** Until then the workflow only builds and checks.

## What a run does

1. **`prepare`** takes the newest stable release, never a draft or a pre-release. It checks the signature of `SHA256SUMS` with the release key, that the `.rpm` files are the ones listed, and that the source archive is of the tag's commit. From these it writes both recipes with their SHA-256, and `makepkg` writes `.SRCINFO`.
2. **`build`** builds each package in a clean chroot with Arch's own `devtools`, runs `namcap`, and compares the licence and notice texts, and for `shellglow-bin` the programs, with the release's. Then it installs the package on a system with nothing but `pacman` and starts it.
3. **`publish`** sends the recipes to the AUR. It is the only job with the key, and it runs nothing of what was built.

It starts:

- **every three hours**, once `AUR_PUBLISH` is `true`. It stops in `prepare` when the AUR has the release already;
- **by hand**: Actions > aur > Run workflow. Without *Publish* it is a trial, which needs no key and publishes nothing;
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
   - Required reviewers, if you want to approve each publication.
4. **Look at both names** in the AUR: <https://aur.archlinux.org/packages?K=shellglow>. If somebody else has one, stop here: the AUR refuses the push, and the name has to be settled with them.
5. **A trial**: run the workflow without *Publish*, and read the recipes in the log of `prepare`.
6. **The first publication**: run it with *Publish* and *Allow a package's first publication*. This takes the names. Begin with a release whose packages have `THIRD-PARTY-NOTICES.txt`; 0.3.1 has none.
7. **From then on by itself**: set the repository variable `AUR_PUBLISH` to `true` (Settings > Secrets and variables > Actions > Variables).

The recipes carry Shellglow's own licence, GPL-3.0-only. Arch asks for 0BSD before a recipe can move to its official repositories, which would be a decision of its own.

The AUR holds the maintainer responsible for what a workflow sends. Turn on notifications for both packages, and answer comments there.

## When something fails

- **A run failed halfway**: *Re-run failed jobs*, or wait for the next one. What is in the AUR already is left alone.
- **Only `shellglow` doesn't build**: neither package is published, and each scheduled run tries again. Set `AUR_PUBLISH` to `false` until it is fixed, and publish `shellglow-bin` alone by hand.
- **A recipe is wrong, the release is fine**: fix it on `main` (`packaging/arch/PKGBUILD` or `packaging/aur/PKGBUILD-bin.in`), then run by hand with *Publish*, the package, and *pkgrel* one higher than in the AUR. Above 1, `shellglow` takes the recipe on `main` instead of the tag's, so `main` has to name the same version still. `shellglow-bin` alone doesn't need that.
- **"nothing goes back"**: the AUR has a newer version than the newest stable release. The workflow never lowers it.
- **"look at it by hand"**: somebody pushed something this workflow doesn't write. Compare it in the AUR before doing anything.
- **The sum of the source archive differs from what is published**: GitHub makes that archive on request and may one day pack it differently. Compare its content with the tag, then publish with a higher *pkgrel*.
- **"Host key verification failed"**: the server isn't the one in `packaging/aur/known_hosts`. Publish nothing. Only when Arch announces a new key, compare the fingerprint with the one on the AUR's home page and change the file in a pull request.
- **The key may have leaked**: remove it from the AUR account first, then replace the secret.
- **To stop**: set `AUR_PUBLISH` to anything but `true`.

## Trying it here

With Docker and Git (the source package is compiled, and needs about 25 GB of room):

```bash
python3 scripts/release/aur.py select --save release.json
mkdir files
gh release download --repo acebear17/Shellglow --dir files --pattern 'SHA256SUMS*'
curl -fL -o files/source.tar.gz https://github.com/acebear17/Shellglow/archive/v0.3.1.tar.gz   # the tag `select` names
python3 scripts/release/aur.py render --release release.json --files files --out recipes --tree tree --trial
bash packaging/aur/srcinfo.sh recipes/shellglow recipes/shellglow-bin
python3 scripts/release/aur.py check --version 0.3.1 recipes/shellglow recipes/shellglow-bin
bash packaging/aur/run.sh recipes/shellglow-bin tree
```

The recipes name `aarch64` too, for Arch Linux ARM. Those are checked as text and by their sums, but built and started on `x86_64` only.
