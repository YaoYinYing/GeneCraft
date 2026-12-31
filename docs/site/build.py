#!/usr/bin/env python3
"""Build the GitHub Pages documentation site into `_site/`.

The sources stay where they are in the repository (`README.md`-style root documents and
`docs/*.md`). Pandoc renders GitHub-flavoured Markdown to HTML, and relative links are rewritten
to the pages of this site (or to GitHub for files that are not part of the site). Images and
screenshots are never stored in the repository: they are linked from the `documents` pre-release.

Run from anywhere: `python3 docs/site/build.py` (needs `pandoc`).
"""
import html
import os
import re
import shutil
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SITE = os.path.join(ROOT, "_site")
REPO = "https://github.com/YaoYinYing/GeneCraft"
BLOB = REPO + "/blob/main/"
RAW = "https://raw.githubusercontent.com/YaoYinYing/GeneCraft/main/"

# Navigation sections, in the order of the site.
SECTIONS = [
    ("Intro & features", [("index.html", "Overview"), ("features.html", "Features")]),
    (
        "User manual",
        [
            ("user-manual.html", "User manual"),
            ("project-workspace.html", "Experiment workspace"),
            ("mcp.html", "MCP server"),
            ("release-notes.html", "Release notes"),
        ],
    ),
    (
        "Developer docs",
        [
            ("development.html", "Developer docs"),
            ("interoperability.html", "Interoperability"),
            ("development-provenance.html", "Provenance"),
            ("lessons.html", "Lessons"),
        ],
    ),
]

# (output page, source file, page title)
PAGES = [
    ("index.html", "docs/index.md", "GeneCraft"),
    ("features.html", "FEATURE.md", "Features"),
    ("user-manual.html", "docs/user-manual.md", "User manual"),
    ("project-workspace.html", "docs/project-workspace.md", "Experiment workspace and project format"),
    ("mcp.html", "docs/mcp.md", "MCP server"),
    ("release-notes.html", "RELEASE_NOTES.md", "Release notes"),
    ("development.html", "docs/development.md", "Developer docs"),
    ("interoperability.html", "docs/interoperability.md", "Interoperability notes"),
    ("development-provenance.html", "docs/development-provenance.md", "Development provenance"),
    ("lessons.html", "LESSONS.md", "Development lessons"),
]

PAGE_MAP = {
    "README.md": "index.html",
    "index.md": "index.html",
    "FEATURE.md": "features.html",
    "features.md": "features.html",
    "LESSONS.md": "lessons.html",
    "lessons.md": "lessons.html",
    "RELEASE_NOTES.md": "release-notes.html",
    "user-manual.md": "user-manual.html",
    "development.md": "development.html",
    "project-workspace.md": "project-workspace.html",
    "mcp.md": "mcp.html",
    "interoperability.md": "interoperability.html",
    "development-provenance.md": "development-provenance.html",
}


def fix_url(url: str) -> str:
    if not url or url.startswith(("http://", "https://", "#", "mailto:", "data:")):
        return url
    path, sep, frag = url.partition("#")
    suffix = ("#" + frag) if sep else ""
    p = path
    while p.startswith("./") or p.startswith("../"):
        p = p[2:] if p.startswith("./") else p[3:]
    if p.startswith("docs/"):
        p = p[5:]
    if p in PAGE_MAP:
        return PAGE_MAP[p] + suffix
    if p.rstrip("/").split("/")[-1] == "releases":
        return REPO + "/releases"
    if p.startswith("assets/"):
        return RAW + p
    if p and not p.startswith("/"):
        return BLOB + p + suffix
    return url


LINK_RE = re.compile(r'(\b(?:href|src)=")([^"]+)(")')


def fix_links(htm: str) -> str:
    def repl(m):
        target = html.unescape(m.group(2))
        return m.group(1) + html.escape(fix_url(target), quote=True) + m.group(3)

    return LINK_RE.sub(repl, htm)


def nav(active: str) -> str:
    groups = []
    for name, links in SECTIONS:
        items = []
        for href, label in links:
            cls = ' class="active"' if href == active else ""
            items.append(f'<a href="{href}"{cls}>{html.escape(label)}</a>')
        groups.append(
            f'<span class="nav-group"><span class="nav-title">{html.escape(name)}</span>'
            + " ".join(items)
            + "</span>"
        )
    return "\n".join(groups)


def page(title: str, active: str, body: str) -> str:
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{html.escape(title)} · GeneCraft</title>
<link rel="stylesheet" href="style.css">
</head>
<body>
<header class="site-header">
  <a class="brand" href="index.html">GeneCraft</a>
  <nav>
{nav(active)}
  </nav>
</header>
<main>
{body}
</main>
<footer>
  <p>GeneCraft is released under the MIT License. <a href="{REPO}">Source code on GitHub</a> · <a href="{REPO}/releases">Releases</a> · <a href="https://github.com/YaoYinYing/GeneCraft/releases/tag/documents">Documentation images</a></p>
</footer>
</body>
</html>
"""


def main() -> None:
    pandoc = shutil.which("pandoc")
    if not pandoc:
        sys.exit("pandoc is required to build the documentation site")
    os.makedirs(SITE, exist_ok=True)
    for out, src, title in PAGES:
        path = os.path.join(ROOT, src)
        res = subprocess.run(
            [pandoc, "-f", "gfm", "-t", "html5", "--wrap=none", path],
            check=True,
            capture_output=True,
            text=True,
        )
        body = fix_links(res.stdout)
        with open(os.path.join(SITE, out), "w", encoding="utf-8") as f:
            f.write(page(title, out, body))
        print("built", out, "from", src)
    shutil.copyfile(os.path.join(ROOT, "docs", "site", "style.css"), os.path.join(SITE, "style.css"))
    open(os.path.join(SITE, ".nojekyll"), "w").close()


if __name__ == "__main__":
    main()
