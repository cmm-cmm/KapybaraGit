# Contributing to Kapybara Git

Thanks for your interest. Issues and pull requests are welcome in **Vietnamese or English**.

By taking part you agree to follow the [Code of Conduct](CODE_OF_CONDUCT.md). Contributions are released under the [MIT License](LICENSE).

## Before you start

- **Bugs:** open an issue with the version (`kapygit --version`), your OS and terminal, `git --version`, and the steps to reproduce. Logs live next to the configuration in `<config>.logs/activity.jsonl`; crashes are written to `crash.log` in the same folder.
- **Features:** open an issue first so we can agree on the behavior before you write code. Kapybara Git favours safety over convenience (see "Safety rules" below).
- **Security problems:** do not open a public issue; follow [SECURITY.md](SECURITY.md).

## Development setup

Requires Rust ≥ 1.88 and Git ≥ 2.38.2.

```sh
git clone https://github.com/cmm-cmm/KapybaraGit
cd KapybaraGit
cargo run -p kapygit -- [repo-path ...]
```

The workspace has three crates:

- `crates/kapygit-core`: Git, configuration, logs, workers, translations. No terminal code.
- `crates/kapygit-tui`: rendering, keys and mouse, screens. Never starts processes.
- `crates/kapygit`: the binary, the event loop, the test driver and the commands for AI agents (`kapygit ai`, `kapygit mcp`).

[docs/architecture.md](docs/architecture.md) describes the layers. [AGENTS.md](AGENTS.md) has the full repository guidelines.

## Checks before every commit

Run all three locally; they must pass:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The project is in an active development phase: the GitHub CI workflow is switched off for now, so these local checks are the gate.

Useful subsets:

- One crate: `cargo test -p kapygit-core`.
- One test file: `cargo test -p kapygit --test driver`.
- One test by name: `cargo test -p kapygit-core -- pull_all`.

Tests create temporary repositories and local bare remotes; they need no network access or accounts. Isolate global Git identity with `GIT_CONFIG_GLOBAL` when a test touches it.

## Conventions

- **Style:** `rustfmt.toml` (width 160). snake_case functions and modules, CamelCase types.
- **UI text:** write the Vietnamese sentence inside `t!("…")` with `{0}` placeholders, and add the English translation to `i18n/en.json`. A test fails when a translation is missing.
- **Every TUI feature also gets an agent command** in `crates/kapygit/src/agent/catalog.rs`.
- **Golden files** in `crates/kapygit-tui/tests/golden/` are never edited by hand. For an intended layout change, record it in "Khác biệt có chủ đích" in `docs/rust-migration.md`, then re-record the affected cases with `KAPYGIT_BLESS=<file> cargo test -p kapygit-tui --test golden_views`.
- **Docs:** update `CHANGELOG.md`, and `docs/usage.md` plus both READMEs when keys or commands change.

## Safety rules

Pull requests that weaken these are not accepted:

- Every write has a preview and a confirmation, and checks the repository again right before it writes.
- No force push, hard reset or automatic retry of a write.
- Protected branches (`main`, `master` and configured ones) are view or pull only.
- Browsing the graph or a diff never checks out or changes the work tree.
- Agent commands that write need `--yes` / `"confirm": true`; previewed actions go through a `*_plan` / `*_apply` pair.

## Commits and pull requests

- Short, imperative subjects, for example `Port the Logs page to Rust`. One concern per commit.
- In the pull request, describe the behavior change, link the issue, and say how you checked it. Add terminal screenshots for UI changes.
