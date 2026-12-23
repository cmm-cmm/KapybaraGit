<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="icon/kapybara-git-brand-kit/kapybara-git-logo-dark-transparent.png">
    <img alt="Kapybara Git" src="icon/kapybara-git-brand-kit/kapybara-git-logo-full-transparent.png" width="340">
  </picture>
</h1>

<p align="center"><b>&gt;_ MULTI-REPO • SYNC • MERGE • GRAPH</b></p>

<p align="center">
  <a href="https://github.com/cmm-cmm/KapybaraGit/actions/workflows/ci.yml"><img alt="Check" src="https://github.com/cmm-cmm/KapybaraGit/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://github.com/cmm-cmm/KapybaraGit/releases"><img alt="Release" src="https://img.shields.io/github/v/release/cmm-cmm/KapybaraGit?include_prereleases&amp;label=release"></a>
  <a href="LICENSE"><img alt="MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <img alt="Rust 1.89+" src="https://img.shields.io/badge/rust-1.89%2B-orange">
  <img alt="Git 2.38.2+" src="https://img.shields.io/badge/git-2.38.2%2B-f05032">
  <a href="https://www.npmjs.com/package/kapygit"><img alt="npm" src="https://img.shields.io/npm/v/kapygit"></a>
  <img alt="Linux · Windows" src="https://img.shields.io/badge/platform-Linux%20%C2%B7%20Windows-555">
</p>

<p align="center"><a href="README.md">Tiếng Việt</a> · <b>English</b> · <a href="https://kapybara.konexforge.com/en/">Website</a> · <a href="docs/usage.md">Guide</a> · <a href="docs/ai.md">AI &amp; MCP</a></p>

Kapybara Git is a terminal dashboard (TUI) for managing many Git repositories at once. It synchronizes every remote, previews and merges branches into `dev` (or a target branch set per repository, or one you pick when you merge), and lets you browse branches, history and diffs without leaving the terminal. Version 2.x is written in Rust: a single executable, no runtime to install.

![Kapybara Git dashboard in English](docs/screenshots/dashboard-en.png)

> **Version 2.5.1.** Binaries for Linux (x86_64, ARM64) and Windows x86_64 are on [GitHub Releases](https://github.com/cmm-cmm/KapybaraGit/releases) and npm. Kapybara Git supports Linux and Windows. The TypeScript version 1.x lives at [cmm-cmm/Kapybara-Git-Type-Stript](https://github.com/cmm-cmm/Kapybara-Git-Type-Stript) and is maintained by another team.

## Features

- **Multi-repository workspace.** Add repositories by path or with `--scan <dir>`. Each one has its own display name, notes, group and target branch. You get live search, filters by state or group, and keys that jump to the repositories that need attention.
- **Safe sync.** Fetches every remote with `--prune`, then fast-forwards local branches in one `update-ref` transaction. It never resets, rebases or force-pushes.
- **Previewed merges.** Merge one repository, the checked ones, or all of them. Every merge shows a preview and asks for confirmation, and SHAs are verified again right before anything is written. Afterwards each repository returns to the branch you were on.
- **Branches and Git graph.** Local and remote branches, a colored lane graph, tags, commit details and per-file diffs. Browsing is read-only. A fast-forward pull runs at once; pushing one branch, committing, stashing and working-tree actions all go through a preview.
- **Logs and workers.** Rotating JSONL logs with filters. Workers run in parallel but queue per repository and per shared Git directory of linked worktrees; Settings shows how they are doing.
- **Icons.** Tabs, panels, repository and branch state, logs and jobs carry icons; pick the `unicode`, `nerd` (Nerd Font), `ascii` or `classic` set in Settings.
- **Two languages.** Vietnamese and English, switched live in Settings. Also: mouse support, a command palette (`Ctrl+P` or `.`) and remappable keys.
- **Every feature available to AI agents.** `kapygit ai <command>` runs without a terminal and prints JSON: workspace, sync, merge, branches, graph, commits, diffs, tags, working tree, stash, rebase, bisect, worktrees, single-branch pull/push, settings… `kapygit mcp` serves the same commands as MCP tools for Claude and other MCP clients. Writes still need a preview and an explicit confirmation, and a running TUI marks what the agent did with `✦`. Register it with Codex, opencode, Claude Code, Claude Desktop, Antigravity, Cursor, VS Code, Gemini CLI or Windsurf using `kapygit mcp install <client>`; shell-only agents get a skill from `kapygit ai skill install`. See [docs/ai.md](docs/ai.md) (Vietnamese; `kapygit ai help` describes every command in English).

The full guide (Vietnamese) is in [docs/usage.md](docs/usage.md). The key table is in [docs/keybindings.md](docs/keybindings.md).

## Compared with lazygit

[lazygit](https://github.com/jesseduffield/lazygit) is a very popular Git TUI, strongest inside one repository. Kapybara Git is an alternative when you work with many repositories: it keeps the whole list, runs Sync, Pull all and Merge all across repositories in one run (with a preview and a conflict forecast), never merges into or from `main`/`master`, and has `kapygit ai`/`kapygit mcp` for AI agents. Inside one repository Kapybara Git has checkout, reword, drop, moving commits, soft/mixed reset, discarding changes (kept in a stash), ignore and ours/theirs conflict resolution; lazygit still has the more complete interactive rebase (Kapybara Git's history edits accept linear history only), custom patches and undo. A feature-by-feature table (in Vietnamese) is in [docs/lazygit.md](docs/lazygit.md). Both only run Git, so you can use them together on the same repositories. See the full comparison on the [website](https://kapybara.konexforge.com/en/#compare).

## Screens

| Key | Screen | Content |
| --- | --- | --- |
| `1` | Workspace | Repositories, their state, checking repositories for batch merge (`Space`, `b`, `B`) |
| `2` | Branch | Branches, Git graph, commit/diff, pull/push one branch |
| `3` | Stash | The selected repository's stashes: files, source branch, saving with options, apply/pop with a conflict check, branch from a stash |
| `4` | Tag | Tags by version, the newest tag in HEAD, where each is on the remotes, changes between two tags, push/delete |
| `5` | Logs | Task history filtered by repository, level or session, with search |
| `6` | Settings | Application settings, language, keys, Git identity, workers and the task queue |

Started inside a Git folder (or one of its subfolders), `kapygit` opens that repository in **2 Branch**. If the repository is not in the workspace yet, it is added **unchecked**: `b`/`B` leave it out until you check it.

## Build and run

You need:

- **Git ≥ 2.38.2**;
- an ANSI/UTF-8 terminal of at least 74 × 24 characters, so the common 80 × 24 default works (110 × 36 or larger recommended);
- **Rust ≥ 1.89** (edition 2024), to build from source.

```bash
git clone https://github.com/cmm-cmm/KapybaraGit
cd KapybaraGit
cargo build --release
./target/release/kapygit --version
```

Command-line options: repository paths, `--scan`, `--logs`, `--settings`, `--workspace`, `--config`, `--lang`, `--color`/`--no-color`, `--help`. Each release has binaries for Linux (x86_64, ARM64) and Windows x86_64 on [GitHub Releases](https://github.com/cmm-cmm/KapybaraGit/releases), with `kapygit.rb` (Homebrew on Linux) and `kapygit.json` (Scoop). Download the archive for your machine, unpack it and put `kapygit` in a directory on your `PATH`. Check the file against `SHA256SUMS.txt` before running it. Or build and install it with Cargo: `cargo install --locked --git https://github.com/cmm-cmm/KapybaraGit kapygit`.

**npm.** Install the binary through npm, with no Rust needed (Git still is):

```bash
npx kapygit                   # run it once
npm install --global kapygit  # install the kapygit command
npx -y kapygit mcp            # MCP server for AI agents
```

Packages exist for Linux x64/ARM64 (glibc) and Windows x64. The release process is in [docs/release.md](docs/release.md).

**Updating.** When a new version is out, the header shows `↑ <version>`. Press `U` in Settings (`6`) to update, or run:

```bash
kapygit update          # check, ask, then update
kapygit update --check  # only check
```

A global npm install and a file from GitHub Releases update themselves (the archive is checked against `SHA256SUMS.txt`); for any other way of installing you get the command to run. The TUI looks for a new version once a day by reading the public tags on GitHub; it sends no data and installs nothing without your yes. Turn it off with `←` on the **Version** row of Settings (`"checkUpdates": false`).

**Configuration:**

- The configuration lives in `$XDG_CONFIG_HOME/kapybara-git/config.json` (or `~/.config/kapybara-git/config.json`). Override it with `--config` or `KAPYBARA_GIT_CONFIG`.
- The format is shared with the TypeScript version, so both versions can use the same file. Schema: [schema/config.schema.json](schema/config.schema.json).

## Safety model

- Every write shows a preview and asks for confirmation. The primary button says exactly what will happen.
- A merge batch goes in this order:
  1. it checks that every repository is clean;
  2. it syncs and plans each one;
  3. before writing, it verifies that every source and target still points at the previewed commit.
- A conflict stops on the target branch, where you can resolve it or abort with `A`.
- `main`, `master` and any protected branch from Settings can be viewed and fast-forward pulled. They are never a merge source or target and are never pushed by a batch.
- Git runs without a shell, with terminal prompts disabled. Credentials and tokens are redacted from logs.

## Project layout

```
crates/
  kapygit-core/   domain: Git, configuration, logs, workers, i18n, action table (no drawing, no keys)
  kapygit-tui/    terminal: keys and mouse, renderer, screens and dialogs (no processes)
  kapygit/        binary: arguments, event loop, test-driver mode
i18n/en.json      English catalog (keys are the Vietnamese text)
schema/           JSON Schema of the configuration
docs/             guide, architecture, migration plan, screenshots
icon/             brand kit: logo, icons, mascot, wordmark, .ico
site/             static project website (HTML/CSS), see site/README.md
npm/kapygit/      npm package: a launcher that picks the binary for the platform
scripts/release/  Homebrew/Scoop manifests and npm packages for a release
```

Each layer depends only on the layers below it. See [docs/architecture.md](docs/architecture.md).

## Logo and brand

<img alt="" src="icon/kapybara-git-brand-kit/kapybara-git-icon-128.png" width="64" align="right">

The logo is a capybara head next to a terminal prompt `>_` and a yellow commit line. The full brand kit lives in [`icon/kapybara-git-brand-kit`](icon/kapybara-git-brand-kit): the logo for light and dark backgrounds, icons from 16 to 1024 px, `kapybara-git.ico` for Windows, a mascot, a wordmark and a terminal banner. Which file to use where is in the [brand kit README](icon/kapybara-git-brand-kit/README.md).

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The **Check** workflow runs these commands on Linux and Windows, plus the integration tests against Git 2.38.2. It runs on pull requests into `main` and on demand (Actions > Check > Run workflow), not on every push to `dev`. The npm launcher has its own tests: `node --test npm/kapygit/test/launcher.test.js`. The integration tests use temporary repositories and bare remotes, so they need no network and no accounts.

**Golden tests.** `crates/kapygit-tui/tests/golden/*.json` hold the 1.x layout, recorded from the TypeScript version during the port; `cargo test` compares cell for cell. Never edit them by hand. An intended layout change is recorded in [docs/differences.md](docs/differences.md) before the affected cases are re-recorded (see [CONTRIBUTING.md](CONTRIBUTING.md)).

**UI text.** Write the Vietnamese sentence in `t!("…")`, with `{0}`, `{1}` for values, and add the English translation to `i18n/en.json`. `cargo test` fails when a translation is missing or its placeholders differ.

## Documentation

- [Usage guide](docs/usage.md) (Vietnamese)
- [Keybindings](docs/keybindings.md)
- [AI agents and scripts (`kapygit ai`, MCP)](docs/ai.md)
- [Architecture](docs/architecture.md)
- [Performance: key response under 150 ms](docs/performance.md)
- [Intended differences from 1.x](docs/differences.md)
- [Feature comparison with lazygit](docs/lazygit.md) (Vietnamese)
- [Releasing: GitHub Releases, npm, website](docs/release.md)
- [Website](https://kapybara.konexforge.com/en/) (source in [site/](site/README.md))
- [Changelog](CHANGELOG.md)

## Contributing

Issues and pull requests are welcome in English or Vietnamese. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md) first. Report security problems privately as described in [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE) © 2026 cmm-cmm.
