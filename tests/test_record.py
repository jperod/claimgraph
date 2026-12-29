"""Saved files: they belong together, show edits, and stay fixed once published."""

import json
import os
import re
import struct
import subprocess
import sys
import zlib
from hashlib import sha256
from pathlib import Path

import pytest

from claimgraph import Graph, Record, engine
from claimgraph.cli import main
from conftest import entry


@pytest.fixture(scope="module")
def record(coffee) -> Record:
    return Record.of(coffee, draws=200)


@pytest.fixture
def graph_file(tmp_path, coffee):
    path = tmp_path / "graph.json"
    path.write_text(json.dumps(coffee.to_json()), encoding="utf-8")
    return path


def read_png(path: Path) -> tuple[int, dict[str, str]]:
    """The width and the text entries. Fails when a part is damaged or in the wrong place."""
    data, place, parts = path.read_bytes(), 8, []
    assert data[:8] == b"\x89PNG\r\n\x1a\n"
    while place < len(data):
        [length] = struct.unpack(">I", data[place : place + 4])
        body = data[place + 4 : place + 8 + length]
        [checksum] = struct.unpack(">I", data[place + 8 + length : place + 12 + length])
        assert checksum == zlib.crc32(body)
        parts.append((body[:4], body[4:]))
        place += 12 + length
    assert parts[0][0] == b"IHDR" and parts[-1] == (b"IEND", b"")
    width, height, depth, colours, *_, interlaced = struct.unpack(">IIBBBBB", parts[0][1])
    assert (depth, interlaced) == (8, 0)
    pixels = zlib.decompress(b"".join(body for kind, body in parts if kind == b"IDAT"))
    # Every row starts with one byte that says how it was packed, from 0 to 4.
    row = 1 + width * {2: 3, 6: 4}[colours]
    assert len(pixels) == row * height and max(pixels[::row]) <= 4
    text = [body.decode("latin-1").split("\0") for kind, body in parts if kind == b"tEXt"]
    return width, dict(text)


def test_a_record_survives_a_round_trip(tmp_path, record):
    files = record.save(tmp_path / "coffee", png_text={"Data": "abc"})
    assert Record.load(files.record) == record
    width, text = read_png(files.picture)
    assert text == {"Data": "abc"}
    assert width > 1000
    assert (
        "<title>Coffee Chain: a roastery without a loan? (made-up example)</title>"
        in files.page.read_text(encoding="utf-8")
    )


def test_without_a_view_every_topic_becomes_a_block(data):
    del data["view"]
    for metric in data["metrics"]:
        metric["topic"] = "Money" if "USD" in metric["unit"] else ""
    picture = Record.of(Graph.read(data), draws=1).draw()
    blocks = set(re.findall(r'data-block="([^"]+)"', picture))
    plain = {metric["id"] for metric in data["metrics"] if not metric["topic"]}
    assert blocks == {"topic Money", "all cases", *plain}


def test_an_edited_record_is_refused(tmp_path, record):
    path = record.save(tmp_path / "coffee").record
    path.write_text(
        path.read_text(encoding="utf-8").replace('"value": 21.0', '"value": 12.5'), encoding="utf-8"
    )
    with pytest.raises(ValueError, match="changed after it was written"):
        Record.load(path)


def test_a_model_is_not_overwritten_by_its_own_record(graph_file, record):
    model = graph_file.read_text(encoding="utf-8")
    with pytest.raises(FileExistsError, match="choose another output name"):
        record.save(graph_file.with_suffix(""))
    assert graph_file.read_text(encoding="utf-8") == model


def test_a_page_of_somebody_else_is_not_overwritten(tmp_path, record):
    mine = tmp_path / "report.html"
    mine.write_text("my own page", encoding="utf-8")
    with pytest.raises(FileExistsError, match=r"report\.html exist without a record"):
        record.save(tmp_path / "report")
    assert mine.read_text(encoding="utf-8") == "my own page"


def test_a_huge_picture_gets_smaller():
    svg = '<svg xmlns="http://www.w3.org/2000/svg" width="500000" height="2000"></svg>'
    header = engine.png(svg)[16:24]
    width, height = struct.unpack(">II", header)
    assert 40e6 < width * height < 51e6


def test_a_draft_can_be_replaced_but_a_published_record_cannot(tmp_path, record):
    base = tmp_path / "coffee"
    record.save(base)
    published = record.model_copy(update={"is_draft": False})
    path = published.save(base).record
    before = path.read_bytes()
    with pytest.raises(FileExistsError, match="is published"):
        record.save(base)
    assert path.read_bytes() == before


def test_command_line_checks_calculates_and_publishes(graph_file, tmp_path, capsys):
    assert main(["check", str(graph_file)]) == 0
    assert main(["calculate", str(graph_file), "--draws", "10"]) == 0
    printed = capsys.readouterr().out
    assert "No problems found." in printed
    assert "The chain needs a loan. Money left: -$1.14m" in printed
    assert "Profit margin: " in printed and "changes the answer" in printed

    publish = ["publish", str(graph_file), "--draws", "10", "--output", str(tmp_path / "coffee")]
    assert main(publish) == 0
    assert main(publish) == 1
    assert "is published" in capsys.readouterr().err


def test_command_line_cannot_publish_a_template(graph_file, tmp_path, capsys):
    """It doesn't have the template, so it can't see an edited formula. A draft says what it is."""
    data = json.loads(graph_file.read_text(encoding="utf-8"))
    data["template"] = {"name": "coffee-method", "sha256": "0" * 64}
    graph_file.write_text(json.dumps(data), encoding="utf-8")
    options = [str(graph_file), "--draws", "10", "--output", str(tmp_path / "coffee")]
    assert main(["publish", *options]) == 1
    assert "built with the template 'coffee-method'" in capsys.readouterr().err
    assert main(["draw", *options]) == 0


@pytest.mark.parametrize(
    ("content", "wanted"),
    [
        ("[" * 200_000, "too many levels"),
        (json.dumps({"graph": {}, "sha256": sha256(b'{"graph":{}}').hexdigest()}), "no results"),
        ("no json", "Expecting value"),
    ],
)
def test_command_line_explains_a_broken_file(tmp_path, capsys, content, wanted):
    path = tmp_path / "broken.json"
    path.write_text(content, encoding="utf-8")
    assert main(["check", str(path)]) == 1
    assert wanted in capsys.readouterr().err


def test_command_line_prints_every_letter_into_a_pipe(tmp_path, data):
    """On Windows a pipe starts with an old character set, which has no letters for this name."""
    entry(data["metrics"], "margin")["name"] = "Łódź ≥ 東京"
    path = tmp_path / "graph.json"
    path.write_text(json.dumps(data), encoding="utf-8")
    done = subprocess.run(
        [sys.executable, "-m", "claimgraph.cli", "calculate", str(path), "--draws", "10"],
        env=os.environ | {"PYTHONIOENCODING": "cp1252"},
        capture_output=True,
    )
    assert done.returncode == 0, done.stderr
    assert "Łódź ≥ 東京" in done.stdout.decode("utf-8")


def test_command_line_refuses_a_seed_that_the_page_would_round(graph_file, capsys):
    for seed in (str(2**53), "9" * 5_000):
        with pytest.raises(SystemExit):
            main(["calculate", str(graph_file), "--seed", seed])
    assert "is more than 9007199254740991" in capsys.readouterr().err


def test_command_line_explains_a_rejection(graph_file, capsys):
    data = json.loads(graph_file.read_text(encoding="utf-8"))
    data["claims"][0].pop("reasoning")
    graph_file.write_text(json.dumps(data), encoding="utf-8")
    assert main(["check", str(graph_file)]) == 1
    assert "[missing_field] shops: 'reasoning' is missing" in capsys.readouterr().err
