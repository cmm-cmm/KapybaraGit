# kapygit

**Kapybara Git** is a terminal dashboard (TUI) for many Git repositories at once: it synchronizes every remote, previews and merges branches, and lets you work with branches, commits, stashes and tags without leaving the terminal. It also has a JSON command line and an MCP server for AI agents.

This package installs the prebuilt `kapygit` binary for your machine. No Rust toolchain needed; **Git ≥ 2.38.2** must be installed.

```bash
npx kapygit                   # run once
npm install --global kapygit  # install the kapygit command
kapygit --scan ~/projects     # find and add every repository in a folder
```

`kapygit update` checks for a new version and, after you agree, runs `npm install --global` for it.

| Platform | Package |
| --- | --- |
| Linux x64 / ARM64 (glibc) | `@cmm_cmm/kapygit-linux-x64`, `@cmm_cmm/kapygit-linux-arm64` |
| Windows x64 (also ARM64 through emulation) | `@cmm_cmm/kapygit-win32-x64` |

Kapybara Git supports Linux and Windows. Linux with musl (Alpine) has no prebuilt binary: build it with Rust (`cargo install --locked --git https://github.com/cmm-cmm/KapybaraGit kapygit`).

npm installs only the package for your platform. Installing with `--omit=optional` skips it; reinstall without that flag. Set `KAPYGIT_BINARY` to run another `kapygit` binary through this command.

For AI agents, `npx -y kapygit mcp` starts the MCP server and `npx kapygit ai help` lists the JSON commands.

Website: <https://kapybara.konexforge.com/en/>. Documentation, screenshots and source: <https://github.com/cmm-cmm/KapybaraGit>. MIT License.
