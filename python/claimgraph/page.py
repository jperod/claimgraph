"""Builds the interactive page: one file with its data, fonts and calculation core inside."""

import base64
import hashlib
import html
import json
import re
from collections.abc import Mapping
from importlib.resources import files
from typing import Any

from claimgraph import engine

_VIEWER = files("claimgraph") / "viewer"


def build(record: Mapping[str, Any]) -> str:
    script = _read("page.js")
    script_hash = base64.b64encode(hashlib.sha256(script.encode()).digest()).decode()
    parts = {
        # Only this script may run, and nothing may be loaded from the network.
        "policy": (
            f"default-src 'none'; script-src 'sha256-{script_hash}' 'wasm-unsafe-eval'; "
            "style-src 'unsafe-inline'; font-src data:; base-uri 'none'; form-action 'none'"
        ),
        "title": html.escape(record["graph"]["title"]),
        "styles": "\n".join([*map(_font_face, engine.fonts()), engine.page_colours()])
        + _read("page.css"),
        # "<" could otherwise end the script element early.
        "record": json.dumps(record, ensure_ascii=False).replace("<", "\\u003c"),
        "core": base64.b64encode(engine.browser_module()).decode(),
        "script": script,
    }
    return re.sub(r"\{\{(\w+)\}\}", lambda match: parts[match[1]], _read("page.html"))


def _read(name: str) -> str:
    return (_VIEWER / name).read_text(encoding="utf-8")


def _font_face(font: tuple[int, bytes]) -> str:
    weight, data = font
    url = f"data:font/ttf;base64,{base64.b64encode(data).decode()}"
    return f"@font-face{{font-family:Inter;font-weight:{weight};src:url({url})}}"
