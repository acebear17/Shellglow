# Budgets

The budgets of ADR 0008 #4 are tests, so CI can fail on them:
- `cargo test --release -p shellglow-core --test budgets -- --nocapture`
- `cargo test --release -p shellglow-ui --test startup -- --nocapture`
