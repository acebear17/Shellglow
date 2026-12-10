<!-- The title becomes the commit message: use a Conventional Commit, e.g. "fix(hosts): keep the group open after a move". -->

## What and why

<!-- What this changes, and why. Link the issue: "Closes #123". -->

## Checks

- [ ] Every check in CONTRIBUTING.md passes locally.
- [ ] Each commit is signed off (`git commit -s`).
- [ ] New words are in `i18n/shellglow-ui.pot` and translated in every language under `i18n/`.
- [ ] A change to what the app does is described in the manual (`crates/shellglow-ui/help/`), in every language.
- [ ] A new setting has a key in `policy/schema.toml`, and the generated files are regenerated.
- [ ] A change that needs a decision has an ADR.
