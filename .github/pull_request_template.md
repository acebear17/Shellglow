<!-- The title becomes the commit message: use a Conventional Commit, e.g. "fix(hosts): keep the group open after a move". -->
<!-- For a small fix or a change to documentation, the first section and the boxes that apply are enough. Delete the rest. -->

## What and why

<!-- What this changes, and why. "Closes #123" only when everything the issue asks for is done; otherwise "Refs #123" and what is left. -->

## What people will notice

<!-- What changes in the app, and where to find it. A picture for a change you can see. "Nothing" for internal work: say if it is a library or a foundation that nothing reaches yet. -->

## How it was checked

<!-- Only what you did. Words to use: source inspected, compiles, unit tested, integration tested, run in the shipped app (say the system), not verified, blocked by … -->

- Tests added:
- Checks run here:
- Run in the app:
- Not verified, other systems, and what is left:

## Done

<!-- Tick what applies; write "n/a" after what doesn't. What each means: docs/dev/engineering-standards.md -->

- [ ] The checks for this kind of change pass here (`CONTRIBUTING.md`), and each commit is signed off (`git commit -s`).
- [ ] A fix has a test that fails without it; no test, budget or lint was loosened.
- [ ] A feature for people can be reached and used in the shipped app, with the real provider, and obeys settings and policy.
- [ ] New words are in `i18n/shellglow-ui.pot` and translated in every language under `i18n/`.
- [ ] A change to what the app does is described in the manual (`crates/shellglow-ui/help/`), in every language, and in `README.md`, `PRIVACY.md` and `ROADMAP.md` where they speak of it.
- [ ] A new setting has a key in `policy/schema.toml`, and the generated files are regenerated.
- [ ] A change that needs a decision has an ADR.
