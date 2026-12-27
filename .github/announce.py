"""Tells the Discord server about a new version: announce.py <tag> <file with the notes>
The address of the webhook comes from DISCORD_WEBHOOK. Without it nothing is sent."""
import json
import os
import re
import sys
import urllib.request

REPO = "https://github.com/fursonek/smooth"
PICTURE = "https://raw.githubusercontent.com/fursonek/smooth/main/docs/images/dark.jpg"
SIGNS = {"New": "✨", "Better": "💫", "Fixed": "🔧"}
# More than this many points of one kind are a wall of text; the rest is behind a button.
MOST = 8


def sections(notes):
    """The notes as [heading, points or paragraphs], with the lines of each joined again."""
    out = [["", []]]
    fresh = True
    for line in notes.splitlines():
        if line.startswith("### "):
            out.append([line[4:].strip(), []])
            fresh = True
        elif not line.strip():
            # What follows a gap and is no point does not belong to the list above it.
            fresh = True
        elif line.startswith("- "):
            out[-1][1].append(line)
            fresh = False
        elif fresh:
            out.append(["", [line]])
            fresh = False
        else:
            out[-1][1][-1] += " " + line.strip()
    return [s for s in out if s[1]]


def message(tag, notes):
    version, page = tag.removeprefix("v"), f"{REPO}/releases/tag/{tag}"
    text = lambda t: {"type": 10, "content": t}
    line = {"type": 14, "divider": True, "spacing": 1}
    parts = [
        {"type": 12, "items": [{"media": {"url": PICTURE}, "description": "The bar, the home panel, quick settings and Start"}]},
        text(f"# 🎉 Smooth {version}\nAlready using it? The pill offers the new version by itself."),
    ]
    room = 3300
    for heading, points in sections(notes):
        some = points[:MOST]
        body = "\n".join(some)
        if heading:
            body = f"### {SIGNS.get(heading, '•')} {heading}\n{body}"
        if len(points) > len(some):
            body += f"\n-# and {len(points) - len(some)} more"
        if len(body) > room:
            continue
        room -= len(body)
        parts += [line, text(body)]
    button = lambda sign, label, url: {"type": 2, "style": 5, "label": label, "url": url, "emoji": {"name": sign}}
    parts.append({"type": 1, "components": [button("⬇️", "Download", page), button("📜", "Everything that is new", page)]})
    return {
        "flags": 1 << 15,
        "allowed_mentions": {"parse": []},
        "components": [{"type": 17, "accent_color": 0x8C7BFF, "components": parts}],
    }


def send(where, body):
    r = urllib.request.Request(where + "?wait=true&with_components=true", json.dumps(body).encode(), {"Content-Type": "application/json", "User-Agent": "DiscordBot (https://discord.com, 1.0)"})
    with urllib.request.urlopen(r, timeout=30) as a:
        return json.load(a)


if __name__ == "__main__":
    with open(sys.argv[2], encoding="utf-8") as f:
        body = message(sys.argv[1], f.read())
    where = os.environ.get("DISCORD_WEBHOOK", "").strip()
    if not re.fullmatch(r"https://discord\.com/api/webhooks/\d+/[\w-]+", where):
        print("no webhook, so nobody is told")
    else:
        send(where, body)
        print("told")
