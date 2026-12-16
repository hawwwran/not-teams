#!/usr/bin/env python3
"""Builds assets/emoji/all.bin: every Fluent Emoji (Flat style, default skin tone) packed into
one zlib-compressed file, for drawing emoji characters in text in colour (src/emoji.rs).

Usage: python3 -I tools/emoji_bundle.py <empty download folder> <output .bin>

Downloads from microsoft/fluentui-emoji at a pinned commit (MIT licence, assets/emoji/LICENSE).
Format before compression: b"NTEMOJI1", then per emoji: u8 key length, the key (hex code
points joined by "-", without U+FE0F), u32 little-endian SVG length, the SVG.
"""
import concurrent.futures
import json
import pathlib
import struct
import sys
import urllib.parse
import urllib.request
import zlib

COMMIT = "1ffb34c752ecf5d402f04cfb4b392c77f57c54bc"  # 2026-08-24
TREE = f"https://api.github.com/repos/microsoft/fluentui-emoji/git/trees/{COMMIT}?recursive=1"
RAW = f"https://raw.githubusercontent.com/microsoft/fluentui-emoji/{COMMIT}/"


def fetch(url):
    with urllib.request.urlopen(url, timeout=60) as r:
        return r.read()


def cached(folder, path):
    local = folder / path.replace("/", "__")
    if not local.exists():
        local.write_bytes(fetch(RAW + urllib.parse.quote(path)))
    return local.read_bytes()


def main():
    folder, output = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    folder.mkdir(parents=True, exist_ok=True)
    tree = json.loads(fetch(TREE))
    assert not tree["truncated"]
    paths = [e["path"] for e in tree["tree"] if e["type"] == "blob"]
    by_dir = {}
    for p in paths:
        parts = p.split("/")
        if parts[0] != "assets" or len(parts) < 3:
            continue
        d = by_dir.setdefault(parts[1], {})
        if parts[-1] == "metadata.json":
            d["meta"] = p
        elif p.endswith(".svg") and (p == f"assets/{parts[1]}/Flat/{parts[-1]}" or "/Default/Flat/" in p):
            d["svg"] = p

    def one(name):
        d = by_dir[name]
        meta = json.loads(cached(folder, d["meta"]))
        svg = cached(folder, d["svg"])
        lowered = svg.lower()
        assert b"<script" not in lowered and b"href=\"http" not in lowered, d["svg"]
        key = "-".join(cp for cp in meta["unicode"].lower().split() if cp != "fe0f")
        return key, svg

    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        entries = dict(pool.map(one, sorted(n for n, d in by_dir.items() if "meta" in d and "svg" in d)))
    out = bytearray(b"NTEMOJI1")
    for key in sorted(entries):
        svg = entries[key]
        out += struct.pack("<B", len(key)) + key.encode() + struct.pack("<I", len(svg)) + svg
    output.write_bytes(zlib.compress(bytes(out), 9))
    print(f"{len(entries)} emoji, {len(out)} bytes, {output.stat().st_size} compressed")


main()
