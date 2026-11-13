## What changes / Thay đổi gì

<!-- The behavior change, and the issue it closes (Closes #…). -->

## How it was checked / Đã kiểm tra thế nào

- [ ] `cargo fmt --check`
- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo test`
- [ ] Tried in a real terminal (which OS and terminal?)

## Checklist

- [ ] Writes keep a preview and a confirmation; no force, reset or automatic retry.
- [ ] New UI text is in `t!("…")` with its English translation in `i18n/en.json`.
- [ ] A new TUI feature also has its agent command in `crates/kapygit/src/agent/catalog.rs`.
- [ ] `CHANGELOG.md` updated; `docs/usage.md` and both READMEs updated if keys or commands changed.
- [ ] Screenshots attached for UI changes.
