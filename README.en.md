# Kapybara Git

[Tiếng Việt](README.md) · **English**

A terminal dashboard (TUI) written in TypeScript for managing many Git repositories: it synchronizes every remote, previews and merges branches into `dev` (or a target you choose per repo), and lets you browse branches, history and diffs without leaving the terminal.

![Kapybara Git dashboard in English](docs/dashboard-en.png)

More screens: [Branch / Git graph](docs/graph-en.png) · [Command palette](docs/command-palette.png) · [Logs](docs/logs.png) · [Workers](docs/workers.png) · [Settings](docs/settings.png). The interface is available in **Vietnamese and English**; the README in Vietnamese covers every feature in more depth.

## Requirements

- Node.js ≥ 22.18, Git ≥ 2.38.2 and npm.
- A terminal with ANSI colors and UTF-8, at least 74 × 26 characters (110 × 36 or larger recommended).
- No runtime dependencies: the source runs directly on Node, the installed package uses the compiled JavaScript in `dist/`.

## Install and run

From a packaged release (see the repository's **GitHub Releases**):

```bash
npm install -g ./kapybara-git-<version>.tgz
kapygit --color
npm uninstall -g kapybara-git   # remove the command again
```

From the source checkout:

```bash
npm ci
npm start -- --color            # or: npm link, then kapygit from any folder
npm start -- --help             # every option, in the current display language
```

On Windows, `run.bat` starts the app with colors; it remembers the folder it was called from.

### Where it opens

- **Inside a Git folder** (or any subfolder of one), `kapygit` opens that repository straight in **2 Branch**. A repository that is not in the workspace yet is added **unchecked**: it stays out of `b` (merge checked repos) and `B` (merge all) until you check it once with `Space` in Workspace. A repository that is already listed keeps its state.
- Elsewhere, or with `--workspace`, it opens on **1 Workspace**. Repo paths on the command line, `--scan <dir>`, `--logs` and `--settings` keep their own start screen.
- Several sessions may share one configuration: each save applies its change to the newest file, so a repository added in one session is not lost by another.

## Language

Switch between Tiếng Việt and English in **Settings** (`5`, then `n`); the choice is saved. For a single run use `--lang en` or `KAPYGIT_LANG=en`, which take precedence over the saved setting. Dates follow the language's locale.

## Screens and main keys

| Key | Action |
| --- | --- |
| `1`–`5` | Workspace · Branch · Logs · Workers · Settings |
| `Ctrl+P` | Command palette: commands for the current screen, recently used commands first, and repositories by name |
| `?` | Help for the current screen |
| `/` | Search repositories as you type (ignores accents, matches path, notes and group) |
| `n` / `N` | Next / previous repository that needs attention (changes, ahead/behind, operation in progress, error, offline) |
| `V` | Filter the list: all → attention → changes → errors/offline → each group |
| `Space` | Check / uncheck the repository (or branch) for batch merge |
| `m` / `b` / `B` | Merge the current repo / the checked repos / all repos — always with a preview and confirmation |
| `f` / `F` | Fetch + fast-forward the repo / fetch every repository |
| `p` / `P` | Pull / push one selected branch (preview first) |
| `e` | Edit display name, notes and group · `E` rename only (also in Branch) |
| `o` | Action menu for the selected repository · `O` open its folder |
| `q` | Wait for running jobs, save logs, stop workers and quit |

The full list, including Branch, commit/diff and working-tree keys, is generated from the action registry in [docs/keybindings.md](docs/keybindings.md). Keys can be remapped in the configuration (`keybindings`).

## Safety model

- Every write shows a preview and asks for confirmation; the primary button says exactly what will happen (`y · Merge`, `y · Push`, `y · Delete`).
- A merge batch first checks that every repository is clean, then syncs and plans each one; before merging it checks again that every target and source still points at the previewed commit.
- After a successful merge each repository returns to the branch you were working on (Settings → *Return after merge*, on by default). A conflict stops the batch on the target branch so you can resolve it or abort with `A`.
- `main` and `master` (plus any branches you add in Settings) are protected: they can be viewed and fast-forward pulled, never used as merge source or target, never pushed by a batch.
- Sync fetches with `--prune` and fast-forwards local branches with `update-ref`; it never resets, rebases or force-pushes. Browsing branches, history and diffs is read-only.
- Git runs without a shell, with terminal prompts disabled; credentials in URLs and tokens are redacted from logs.

## Configuration

The configuration lives in `$XDG_CONFIG_HOME/kapybara-git/config.json` (or `~/.config/kapybara-git/config.json`); override it with `--config <file>` or `KAPYBARA_GIT_CONFIG`. The schema is in [schema/config.schema.json](schema/config.schema.json). Logs (rotating JSONL) and the status cache are stored next to the configuration.

## Development

```bash
npm ci
npm run check            # strict type check (src, test, scripts) + all tests
npm run package:smoke    # pack, install into a temp prefix and run the TUI tests against it
npm run acceptance       # Linux/macOS + tmux: drive the installed package in a real terminal
node scripts/screenshots.ts   # regenerate docs/*.png from the real TUI (tmux + Playwright)
```

Source layout: `src/cli.ts` (startup, state, one key handler per screen), `src/git*.ts` (Git operations), `src/pool.ts` / `src/worker.ts` / `src/work.ts` (background workers, serialized per repository and per shared Git directory), `src/*-view.ts` (rendering), `src/i18n.ts` + `src/i18n-en.ts` (Vietnamese source text is the key; English catalog). Tests live in `test/` and use `node:test`.

**Releases:** bump `version` in `package.json`, add a `## <version>` section to [CHANGELOG.md](CHANGELOG.md) and push the tag `v<version>`. The Release workflow checks, packs and publishes a GitHub Release with the `.tgz` and the changelog section as notes.
