"""The code in the README runs, and gives the numbers that its comments promise."""

import re
from pathlib import Path

import pytest

README = Path(__file__).parents[1] / "README.md"


def test_the_readme_example(tmp_path, monkeypatch):
    monkeypatch.chdir(tmp_path)
    [code] = re.findall(r"```python\n(.+?)```", README.read_text(encoding="utf-8"), re.DOTALL)
    names: dict = {}
    exec(code, names)
    results = names["results"]
    assert results.value("profit") == pytest.approx(12.0)
    assert results.spread("profit").average == pytest.approx(11.3, abs=0.05)
    assert results.spread("margin").average == pytest.approx(9.4, abs=0.05)
    assert {path.name for path in tmp_path.iterdir()} == {
        "profit.json",
        "profit.html",
        "profit.png",
    }
