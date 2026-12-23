# Security policy

## Supported versions

Kapybara Git is in alpha. Security fixes go into the latest version on the `dev` branch and the next release; older alphas are not patched.

## Reporting a vulnerability

Please **do not open a public issue** for a security problem.

Report it privately through GitHub: open the repository's **Security** tab and choose **Report a vulnerability**. Include:

- the version (`kapygit --version`) and your OS;
- what an attacker can do, and the steps or a repository that reproduces it;
- whether it needs a malicious repository, configuration file or remote.

You should get an answer within 7 days. Once a fix is ready, the advisory is published with credit to you unless you prefer otherwise.

## Scope

Of particular interest:

- a write to a repository, a remote or the configuration that bypasses the preview and confirmation;
- a write to a protected branch, a force push or a reset;
- command or argument injection through repository paths, branch, tag or remote names, or Git configuration;
- `kapygit ai` / `kapygit mcp` performing a write without `--yes` / `"confirm": true`;
- the self-update (`kapygit update`, Settings → `U`, `update_apply`) installing anything other than a published release, or without a confirmation;
- secrets (tokens, credentials in remote URLs) appearing in logs, `crash.log` or agent output.

Besides your own remotes, Kapybara Git contacts only GitHub, for its own updates: once a day the TUI reads the public version tags of this repository (`git ls-remote`; off with `"checkUpdates": false`). An update you confirm goes through npm, or downloads the release archive over HTTPS and checks it against the release's `SHA256SUMS.txt`. The checksum file comes from the same release, so it catches damaged downloads, not a compromised GitHub account.

Kapybara Git runs `git` with your permissions on the repositories you add. Only add repositories you trust: their hooks and Git configuration run as they would with `git` itself.
