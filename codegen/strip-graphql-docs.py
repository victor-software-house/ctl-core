#!/usr/bin/env python3
"""Strip triple-quoted SDL docstrings from a vendored GraphQL schema file."""

import pathlib
import re
import sys


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit("usage: strip-graphql-docs.py <schema-path>")
    path = pathlib.Path(sys.argv[1])
    text = path.read_text(encoding="utf-8")
    stripped = re.sub(r'^[ \t]*"""[\s\S]*?"""[ \t]*\n', "", text, flags=re.MULTILINE)
    path.write_text(stripped, encoding="utf-8")


if __name__ == "__main__":
    main()
