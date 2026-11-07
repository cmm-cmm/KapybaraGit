# Repository Guidelines

## Project Structure & Module Organization

Kapybara Git is a dependency-free TypeScript terminal dashboard for managing Git repositories. `src/cli.ts` controls startup, keyboard input (one `*Keys` function per screen), and application state; pure pieces live beside it (`cli-args.ts`, `startup.ts`, `repo-state.ts`, `merge-preview.ts`) and have unit tests. Git operations live in `src/git.ts`; graph/diff, identity, and runtime checks use the other `git-*.ts` modules. `src/store.ts` persists repository metadata, and `src/journal.ts` writes logs. `src/pool.ts`, `src/worker.ts`, and `src/work.ts` coordinate background jobs. Rendering lives in `src/screen.ts`, `src/views.ts`, and `src/*-view.ts`. Tests are in `test/`; `docs/` contains screenshots referenced by `README.md`.

## Build, Test, and Development Commands

Use Node.js >=22.18.0, npm, and Git. The interactive application requires an ANSI/UTF-8 terminal.

- `npm ci`: install development dependencies from the lockfile.
- `npm start`: launch the dashboard; use `npm start -- --help` for options.
- `npm run dev`: restart automatically when source files change.
- `npm run logs` / `npm run settings`: open those screens directly.
- `npm run typecheck`: check strict TypeScript without emitting files.
- `npm test`: run all tests with Node's built-in test runner.
- `npm run check`: run type checking and tests before submitting changes.

There is no compilation step; Node runs TypeScript source directly.

## Coding Style & Naming Conventions

Follow existing formatting: two-space indentation, single quotes, semicolons, and compact named imports such as `import {test} from 'node:test'`. Use explicit `.ts` extensions for relative imports and `import type` for type-only dependencies. Prefer camelCase functions/variables, PascalCase types/classes, and lowercase hyphenated filenames. Keep syntax compatible with `erasableSyntaxOnly`. No formatter or linter is configured.

## Testing Guidelines

Use `node:test` and `node:assert/strict` in `test/*.test.ts`, with descriptive behavior-based test names. Add regression coverage for changed behavior. Git integration tests create temporary repositories and local bare remotes; clean fixtures with `t.after`. Isolate global identity tests using `GIT_CONFIG_GLOBAL`. Tests require no network accounts. No numeric coverage threshold is configured.

## Commit & Pull Request Guidelines

Existing history uses short, imperative subjects, such as `Add complete Kapybara Git TypeScript TUI application`. Keep commits focused. PRs should describe the behavior change, link relevant issues, and report validation. Include terminal screenshots for UI changes and update README instructions when commands or keybindings change.

## Agent & Safety Instructions

Preserve merge previews and confirmation, dirty-tree safeguards, and read-only graph/diff browsing. Keep test configuration separate from real user configuration. When interacting with Cloudflare, use the `cf` CLI unless the project has a Wrangler configuration file.
