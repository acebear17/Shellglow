<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Packaging fixes of `shellglow` in the AUR

A release's own recipe can't change once it is out. When only the recipe is wrong, its corrected copy goes here as `PKGBUILD-0.4.0`, named after the release. `scripts/release/aur.py` takes it when the workflow `aur` is run with a *pkgrel* above 1. The steps are in [the AUR packages](../../../docs/dev/aur.md#when-something-fails).
