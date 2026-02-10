# Contributing

## Development setup

1. Install Rust (stable) and `gh`.
2. Copy `.env.example` to `.env` and set required values.
3. Run `cargo check -p power-fixer`.

## Pull requests

- Keep changes focused and minimal.
- Add or update docs when behavior changes.
- Run formatting and checks before opening a PR:

```bash
cargo fmt --all
cargo check -p power-fixer
```
