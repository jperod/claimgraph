"""The file that keeps a graph together with its results, and the page and picture made from it."""

import hashlib
import json
import struct
import zlib
from collections.abc import Mapping
from pathlib import Path
from typing import Any, Literal, NamedTuple, Self

from pydantic import BaseModel, ConfigDict

from claimgraph import engine, page
from claimgraph.models import Graph
from claimgraph.results import Results


class SavedFiles(NamedTuple):
    record: Path
    page: Path
    picture: Path


class Record(BaseModel):
    """A graph and its results. A draft can be written again; a published record never changes."""

    model_config = ConfigDict(extra="forbid", frozen=True)

    format_version: Literal[1] = 1
    is_draft: bool = True
    graph: Graph
    results: Results

    @classmethod
    def of(
        cls,
        graph: Graph,
        *,
        draws: int = engine.DEFAULT_DRAWS,
        seed: int = engine.DEFAULT_SEED,
    ) -> Self:
        # A copy, so that later changes to the graph can't part it from these results.
        graph = graph.model_copy(deep=True)
        return cls(graph=graph, results=graph.calculate(draws=draws, seed=seed))

    @property
    def content(self) -> dict[str, Any]:
        return {
            "format_version": self.format_version,
            "is_draft": self.is_draft,
            "graph": self.graph.to_json(),
            "results": self.results.model_dump(mode="json", by_alias=True),
        }

    @classmethod
    def load(cls, path: Path | str) -> Self:
        """Reads a record and checks that nobody changed it after it was written."""
        content = _read(Path(path))
        if missing := {"graph", "results"} - content.keys():
            raise ValueError(f"{Path(path).name} has no {' and no '.join(sorted(missing))}")
        graph = Graph.read(content.pop("graph"))
        return cls(graph=graph, results=Results.model_validate(content.pop("results")), **content)

    def draw(self) -> str:
        """The first view as SVG."""
        content = self.content
        return engine.draw(content["graph"], content["results"])

    def save(self, base: Path | str, *, png_text: Mapping[str, str] | None = None) -> SavedFiles:
        """Writes `<base>.json`, `.html` and `.png`. Refuses to replace a published record.

        `png_text` is stored inside the PNG, for tools that check which data a picture belongs to.
        """
        base = Path(base)
        files = SavedFiles(*(base.with_name(base.name + end) for end in (".json", ".html", ".png")))
        if not files.record.exists():
            if others := [path.name for path in (files.page, files.picture) if path.exists()]:
                raise FileExistsError(
                    f"{' and '.join(others)} exist without a record beside them; choose another"
                    " output name, so that they aren't overwritten"
                )
        else:
            if not _is_record(files.record):
                raise FileExistsError(
                    f"{files.record.name} exists and is not a saved record; choose another output"
                    " name, so that it isn't overwritten"
                )
            if not _read(files.record)["is_draft"]:
                raise FileExistsError(
                    f"{files.record.name} is published; save under a new date instead"
                )
        content = self.content
        content["sha256"] = _fingerprint(content)
        text = json.dumps(content, indent=2, ensure_ascii=False) + "\n"
        # The record is replaced last, so after a failure the old one still allows another try.
        written = {
            files.picture: _with_text(engine.png(self.draw()), png_text or {}),
            files.page: page.build(content).encode(),
            files.record: text.encode(),
        }
        base.parent.mkdir(parents=True, exist_ok=True)
        for path, data in written.items():
            path.with_name(path.name + ".new").write_bytes(data)
        for path in written:
            path.with_name(path.name + ".new").replace(path)
        return files


def _is_record(path: Path) -> bool:
    content = json.loads(path.read_text(encoding="utf-8"))
    return isinstance(content, dict) and "sha256" in content


def _read(path: Path) -> dict[str, Any]:
    """The content of a saved record, without its fingerprint."""
    content = json.loads(path.read_text(encoding="utf-8"))
    stored = content.pop("sha256", None) if isinstance(content, dict) else None
    if stored is None:
        raise ValueError(f"{path.name} is not a saved record")
    if stored != _fingerprint(content):
        raise ValueError(f"{path.name} was changed after it was written")
    return content


def _fingerprint(content: Mapping[str, Any]) -> str:
    text = json.dumps(content, sort_keys=True, ensure_ascii=False, separators=(",", ":"))
    return hashlib.sha256(text.encode()).hexdigest()


def _with_text(png: bytes, entries: Mapping[str, str]) -> bytes:
    """Adds text entries to a PNG, straight after its header."""
    header_end = 8 + 25
    chunks = b""
    for key, value in entries.items():
        body = b"tEXt" + key.encode("latin-1") + b"\0" + value.encode("latin-1")
        chunks += struct.pack(">I", len(body) - 4) + body + struct.pack(">I", zlib.crc32(body))
    return png[:header_end] + chunks + png[header_end:]
