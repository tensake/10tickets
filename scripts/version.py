#!/usr/bin/env python3
"""Derive a single stable release tag from the server and client manifests."""
from pathlib import Path
import re
import sys
import tomllib

root = Path(__file__).resolve().parents[1]
versions = {tomllib.loads((root / file).read_text())["package"]["version"]
            for file in ("Cargo.toml", "web/Cargo.toml")}
if len(versions) != 1:
    sys.exit("Version mismatch between server and client")
tag = "v" + versions.pop()
if not re.fullmatch(r"v(0|[1-9][0-9]*)(?:\.(0|[1-9][0-9]*)){2}", tag):
    sys.exit("Expected a stable X.Y.Z version")
if sys.argv[1:] and sys.argv[1:] != [tag]:
    sys.exit("Tag does not match " + tag)
print(tag)
