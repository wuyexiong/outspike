## Summary

Describe the change and why it is needed.

## Changes

- ...

## Verification

- [ ] `python3 scripts/check-static-gates.py` (Zero-Emoji & Windows `assets/icon.ico` check)
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `OUTSPIKE_CONFIG_DIR="$(mktemp -d)" cargo test --workspace`
- [ ] Updated `README.md` / `README.zh-CN.md` and `CHANGELOG.md` (`[Unreleased]`) if user-visible
