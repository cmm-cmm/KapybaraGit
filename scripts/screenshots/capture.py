#!/usr/bin/env python3
"""Captures kapygit screens as PNG images through a terminal emulator (pyte) and Chromium.

Usage: capture.py <kapygit binary> <config.json> <workdir> <out.png> <cols> <rows> [keys...]

Each key argument is sent after the previous screen settled; escape sequences use Python
escapes ("\\r", "\\x1b[C"). Needs `pip install pyte` and Node with Playwright.
"""
import codecs, fcntl, html, json, os, pty, select, struct, subprocess, sys, termios, time
import pyte

binary, config, workdir, out, cols, rows = sys.argv[1:7]
cols, rows = int(cols), int(rows)
keys = [codecs.decode(k, "unicode_escape") for k in sys.argv[7:]]
screen = pyte.Screen(cols, rows)
stream = pyte.ByteStream(screen)
env = dict(os.environ, TERM="xterm-256color", COLORTERM="truecolor", KAPYGIT_NO_WATCH="1")
pid, fd = pty.fork()
if pid == 0:
    os.chdir(workdir)
    os.execve(binary, [binary, "--config", config, "--color"], env)
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

def pump(seconds):
    end = time.time() + seconds
    while time.time() < end:
        ready, _, _ = select.select([fd], [], [], max(0, end - time.time()))
        if ready:
            try:
                stream.feed(os.read(fd, 1 << 16))
            except OSError:
                return

pump(2.5)
for key in keys:
    os.write(fd, key.encode())
    pump(1.2)

def color(value, default):
    if value in ("default", None):
        return default
    if len(value) == 6 and all(c in "0123456789abcdefABCDEF" for c in value):
        return "#" + value
    names = {"black": "#000", "red": "#cd3131", "green": "#0dbc79", "yellow": "#e5e510", "blue": "#2472c8",
             "magenta": "#bc3fbc", "cyan": "#11a8cd", "white": "#e5e5e5", "brightblack": "#666", "brightwhite": "#fff"}
    return names.get(value, default)

rows_html = []
for y in range(rows):
    line = screen.buffer[y]
    cells, x = [], 0
    while x < cols:
        ch = line[x]
        fg, bg = color(ch.fg, "#dbe6f7"), color(ch.bg, "#0a101d")
        if ch.reverse:
            fg, bg = bg, fg
        style = "color:%s;background:%s;%s" % (fg, bg, "font-weight:700;" if ch.bold else "")
        text = ch.data or " "
        cells.append('<span style="%s">%s</span>' % (style, html.escape(text)))
        x += 1
    rows_html.append('<div class="r">%s</div>' % "".join(cells))
page = """<!doctype html><meta charset=utf-8><style>
body{margin:0;background:#0a101d}
.t{padding:14px;display:inline-block;font:15px/1.25 'JetBrains Mono','DejaVu Sans Mono',monospace;white-space:pre}
.r{height:1.25em}.r span{display:inline-block;width:1ch;overflow:visible}
</style><div class=t>%s</div>""" % "".join(rows_html)
html_path = out + ".html"
open(html_path, "w").write(page)
os.write(fd, b"q")
pump(0.5)
try:
    os.kill(pid, 9)
except OSError:
    pass
script = """
const { chromium } = require('playwright');
(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ deviceScaleFactor: 2, viewport: { width: 2000, height: 1400 } });
  await page.goto('file://' + process.argv[1]);
  await page.locator('.t').screenshot({ path: process.argv[2] });
  await browser.close();
})();
"""
subprocess.run(["node", "-e", script, os.path.abspath(html_path), os.path.abspath(out)], check=True)
os.remove(html_path)
print("saved", out)
