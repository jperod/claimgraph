"""The café in the README and in the guide for agents runs, and prints what they say."""

import json
import re
from pathlib import Path

import pytest

from claimgraph import Graph, Record
from claimgraph.cli import main

ROOT = Path(__file__).parents[1]
GUIDE = (ROOT / "docs" / "for-agents.md").read_text(encoding="utf-8")


@pytest.fixture
def cafe(tmp_path) -> Path:
    example = re.findall(r"```json\n(.+?)```", GUIDE, re.DOTALL)[0]
    path = tmp_path / "cafe.json"
    path.write_text(example, encoding="utf-8")
    return path


def test_the_example_has_no_problems_and_prints_what_the_guide_says(cafe, capsys):
    assert main(["check", str(cafe)]) == 0
    capsys.readouterr()
    assert main(["calculate", str(cafe)]) == 0
    printed = re.findall(r"```text\n(.+?)```", GUIDE, re.DOTALL)
    assert capsys.readouterr().out == printed[0]
    assert "80% range: -$" in printed[0], "the café can also lose money, and the output says so"


def test_the_picture_of_the_cafe_cuts_nothing_off_and_repeats_no_name(cafe):
    picture = Record.of(Graph.load(cafe)).draw()
    shown = re.findall(r"<text[^>]*>([^<]*)</text>", picture)
    assert [text for text in shown if "80% range" in text and "$" in text and "…" in text] == [
        "80% range: $5.51 to $7.20 per cust…"
    ]
    assert shown.count("Rent") == 1


def test_the_shared_cause_and_the_cases_in_the_guide_fit_the_cafe(cafe):
    """A shared cause makes the range wider, and a rival makes the average lower."""
    _, driven_by, additions, _ = re.findall(r"```json\n(.+?)```", GUIDE, re.DOTALL)
    data = json.loads(cafe.read_text(encoding="utf-8"))
    alone = Graph.read(data).calculate().spread("left_over")
    for claim in data["claims"]:
        if claim["metric"] in ("customers", "spend"):
            claim.update(json.loads(driven_by))
    data["causes"] = json.loads(additions)["causes"]
    together = Graph.read(data).calculate().spread("left_over")
    assert together.percentile_10 < alone.percentile_10 < alone.percentile_90
    assert together.percentile_90 > alone.percentile_90
    data["cases"] = json.loads(additions)["cases"]
    with_rival = Graph.read(data).calculate()
    assert with_rival.spread("left_over").average < together.average
    [average] = [claim for claim in data["claims"] if claim["metric"] == "left_over"]
    data["claims"].append(
        average | {"metric": "average_left", "formula": "across_cases(left_over)"}
    )
    [metric] = [metric for metric in data["metrics"] if metric["id"] == "left_over"]
    data["metrics"].append(metric | {"id": "average_left", "name": "Average over the cases"})
    data["decision"]["metric"] = "average_left"
    assert Graph.read(data).calculate().value("average_left") < with_rival.value("left_over")


@pytest.mark.parametrize(
    "unit", re.findall(r"`([^`]+)`", GUIDE.split("## Units")[1].split("##")[0])
)
def test_every_unit_in_the_guide_is_understood(cafe, unit):
    if unit in ("thousand", "million", "billion", "1 - running_costs"):
        return
    data = json.loads(cafe.read_text(encoding="utf-8"))
    data["metrics"].append(data["metrics"][4] | {"id": "extra", "name": "Extra", "unit": unit})
    data["claims"].append(data["claims"][4] | {"metric": "extra", "unit": unit, "value": 1})
    assert Graph.read(data).check() == []


def test_the_refusal_in_the_guide_is_a_real_one(cafe, capsys):
    data = json.loads(cafe.read_text(encoding="utf-8"))
    del next(c for c in data["claims"] if c["metric"] == "spend")["why_no_source"]
    cafe.write_text(json.dumps(data), encoding="utf-8")
    assert main(["check", str(cafe)]) == 1
    printed = re.findall(r"```text\n(.+?)```", GUIDE, re.DOTALL)
    assert printed[1].strip() in capsys.readouterr().err


def test_the_timeline_in_the_guide_is_the_one_of_the_rain_tank():
    shown = json.loads(re.findall(r"```json\n(.+?)```", GUIDE, re.DOTALL)[3])["timeline"]
    real = json.loads((ROOT / "examples" / "rain_tank.json").read_text(encoding="utf-8"))[
        "timeline"
    ]
    assert shown["first_index"] == real["first_index"]
    assert shown["periods"] == real["periods"][:3]


def test_the_rain_tank_matches_a_calculation_by_hand():
    """Each week brings 60 m^2 x 9 mm x 80% = 432 litres, and 12 beds take 55 litres each."""
    graph = Graph.load(ROOT / "examples" / "rain_tank.json")
    assert graph.check() == []
    results = graph.calculate()
    assert results.value("lowest_level") == pytest.approx(5000 + 8 * (432 - 660))
    assert results.spread("lowest_level").percentile_10 < results.spread("lowest_level").average


def test_the_readme_and_the_example_file_show_the_same_cafe(cafe, capsys):
    example = ROOT / "examples" / "cafe.json"
    assert example.read_text(encoding="utf-8") == cafe.read_text(encoding="utf-8")
    assert main(["calculate", str(example)]) == 0
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    assert f"```text\n{capsys.readouterr().out}```" in readme


@pytest.mark.parametrize(
    "name",
    [path.relative_to(ROOT) for path in ROOT.glob("*.md")]
    + [Path("docs/for-agents.md"), Path("docs/performance.md")],
    ids=str,
)
def test_every_link_to_a_file_works(name):
    text = (ROOT / name).read_text(encoding="utf-8")
    links = re.findall(r"\]\(([^)#:]+)\)", text)
    assert [link for link in links if not (ROOT / name).parent.joinpath(link).exists()] == []
    # PyPI shows the README too, and there a link needs the full address.
    full = r"\((?:https://github\.com/jperod/claimgraph/blob|https://raw\.githubusercontent\.com/jperod/claimgraph)/main/([^)#]+)"
    assert [link for link in re.findall(full, text) if not (ROOT / link).exists()] == []
    assert name != Path("README.md") or links == []
