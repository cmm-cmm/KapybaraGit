# Kapybara Git — logo asset package

Derived from the selected image `image(20261106-073419).png`. The mascot, colors, terminal symbol and wordmark have not been redesigned. The original reference was a raster image with a nearly-white background, so transparency is estimated and reconstructed. Inspect edges in the preview images, especially on dark backgrounds.

## Files
- `kapybara-git-logo-full-transparent.png` — full logo with text, transparent PNG.
- `kapybara-git-symbol-transparent.png` — artwork without the wordmark, for application branding.
- `kapybara-git-wordmark-transparent.png` — separate text artwork.
- `kapybara-git-logo-{512,1024,2048}.png` — square transparent logo canvases.
- `kapybara-git-icon-{16,24,32,48,64,128,256,512,1024}.png` — transparent square app icon sizes.
- `kapybara-git.ico` — multi-size Windows icon.
- `kapybara-git-mascot-transparent.png`, `kapybara-git-mascot-icon-{16,32,64,128,256,512}.png` — tight capybara-focused crop for small badges/favicon cases.
- `kapybara-git-logo.svg`, `kapybara-git-symbol.svg`, `kapybara-git-wordmark.svg` — **SVG containers embedding raster PNG**, not editable vector paths. These preserve source visual fidelity. They are portable SVG documents but cannot scale beyond underlying raster resolution without quality loss.
- `kapybara-git-symbol-vector.svg`, `kapybara-git-wordmark-vector.svg`, `kapybara-git-logo-vector.svg` — **native editable SVG paths**, simplified flat-color tracing of the chosen mark/wordmark. They approximate, rather than reproduce, source gradients and tiny details.
- `kapybara-git-logo-dark-transparent.png`, `kapybara-git-wordmark-dark-transparent.png`, `kapybara-git-logo-dark-vector.svg` — dark-theme versions with near-white brand text.
- `terminal-banner.ts`, `kapybara-git-tui-banner.ansi` — gradient terminal wordmark example for the dependency-free TypeScript TUI.
- `kapybara-git-tui-banner.txt` — ANSI-safe textual header fallback.
- `preview-*.png` — background compositing comparisons.

For an actual terminal UI using ANSI/UTF-8, render the text banner. Images can be used with Kitty/iTerm2/Sixel protocols if the terminal supports them. Avoid placing the full logo in tiny terminal cells; use the symbol or the text header. Transparent edges on dark backgrounds may still show slight light halos because the provided source was already composited on near-white.

### Recommended placements
- README header: `kapybara-git-logo-full-transparent.png`.
- App icon and taskbar: `kapybara-git.ico` or 256–512px PNG icon.
- GitHub profile/project image: `kapybara-git-icon-512.png`.
- TUI: `kapybara-git-tui-banner.txt` or a terminal graphics protocol with `kapybara-git-symbol-transparent.png`.

## Dark-mode caveat
The navy terminal symbol is intentionally dark like the selected concept; on a near-black TUI background it is less contrasted. Prefer the dark variant for the wordmark and the high-contrast ANSI title for small terminal displays. The original logo is preserved in the default light variant.
