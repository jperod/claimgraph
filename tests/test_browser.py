"""The page: its core calculates the same numbers as Python, and it is safe to open."""

import json
import os
import re
from pathlib import Path
from typing import Any

import pytest
from playwright import sync_api as playwright
from wasmtime import Instance, Module, Store

from claimgraph import Graph, Record, engine
from conftest import EXAMPLE, entry


class BrowserCore:
    """Runs the core that is stored inside every page, through the same three calls."""

    def __init__(self) -> None:
        self.store = Store()
        module = Module(self.store.engine, engine.browser_module())
        self.exports = Instance(self.store, module, []).exports(self.store)

    def ask(self, **request: Any) -> dict[str, Any]:
        content = json.dumps(request).encode()
        address = self.exports["allocate"](self.store, len(content))
        memory = self.exports["memory"]
        memory.write(self.store, content, address)
        answer = self.exports["run"](self.store, address, len(content)) & (2**64 - 1)
        start, length = answer >> 32, answer & 0xFFFFFFFF
        return json.loads(bytes(memory.read(self.store, start, start + length)))


def test_the_core_in_a_page_does_not_name_the_computer_that_built_it():
    """People share the pages, and a path often holds the name of a person."""
    core = engine.browser_module()
    assert str(Path.home()).encode() not in core
    assert re.findall(rb"/(?:home|Users|root)/|[A-Z]:.Users", core) == []


def test_the_example_page_is_current(coffee, tmp_path):
    """The core inside may come from another computer. Everything else has to be the same."""
    saved = (EXAMPLE.with_suffix(".html")).read_text(encoding="utf-8")
    current = Record.of(coffee).save(tmp_path / "page").page.read_text(encoding="utf-8")
    without_core = [re.sub(r'(id="core"[^>]*>)[^<]*', r"\1", text) for text in (saved, current)]
    assert without_core[0] == without_core[1]


def test_the_page_calculates_exactly_what_python_calculates(coffee):
    graph = coffee.to_json()
    options = {"draws": 2_000, "seed": 3}
    in_browser = BrowserCore().ask(command="calculate", graph=graph, options=options)
    # Not approximately: any difference would let the page contradict the published record.
    assert in_browser["results"] == engine.calculate(graph, **options)


def test_the_page_also_refuses_more_draws_than_fit_into_memory(data):
    """5,000 numbers and a million draws are more than a 32-bit number can count."""
    margin = entry(data["claims"], "margin")
    unit = entry(data["metrics"], "margin")
    names = [f"margin_{number}" for number in range(5_000)]
    data["metrics"] += [unit | {"id": name, "name": name} for name in names]
    data["claims"] += [margin | {"metric": name} for name in names]
    options = {"draws": 1_000_000, "seed": 1}
    answer = BrowserCore().ask(command="calculate", graph=data, options=options)
    assert [problem["check"] for problem in answer["problems"]] == ["too_many_draws"]


@pytest.fixture(scope="module")
def browser():
    with playwright.sync_playwright() as driver:
        try:
            chrome = driver.chromium.launch(channel="chrome")
        except playwright.Error as error:
            if os.environ.get("CI"):
                raise
            pytest.skip(f"Chrome is not installed: {error}")
        yield chrome
        chrome.close()


@pytest.fixture
def open_page(browser, tmp_path: Path):
    """Opens a record's page without a network, and fails on any script error."""
    errors: list[str] = []
    context = browser.new_context(offline=True, viewport={"width": 1500, "height": 950})

    def open_record(record: Record, width: int = 1500):
        page = context.new_page()
        page.set_viewport_size({"width": width, "height": 950})
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
        page.goto(record.save(tmp_path / "record").page.as_uri())
        page.wait_for_selector("#diagram svg")
        return page

    yield open_record
    context.close()
    assert errors == []


def test_blocks_open_and_numbers_explain_themselves(open_page, coffee):
    page = open_page(Record.of(coffee, draws=200))
    page.click("[data-block=economics]")
    page.click("[data-metric=margin]")
    panel = page.inner_text("#panel")
    assert "Bean prices can hurt more than they can help" in panel
    assert "The report doesn't say what moves the margin." in panel
    assert "Coffee Chain annual report 2029" not in panel
    page.click("[data-metric=average_money]")
    assert "across_cases(own_money)" in page.inner_text("#panel")


def test_a_small_window_opens_at_the_answer(open_page, coffee):
    page = open_page(Record.of(coffee, draws=200), width=250)
    answer = page.locator(f'[data-metrics~="{coffee.decision.metric}"]').first.bounding_box()
    assert answer["x"] >= 0
    assert answer["x"] + answer["width"] <= 250
    assert page.evaluate("document.getElementById('diagram').scrollLeft") > 0


def test_a_changed_number_changes_the_answer_until_undone(open_page, coffee):
    page = open_page(Record.of(coffee, draws=200))
    page.click("[data-block=economics]")
    page.click("[data-metric=sales_per_shop]")
    page.fill("input[name=middle]", "1100000")
    page.click("text=Recalculate")
    # 10% more sales add 10% to the kept profit, which is $15.9m on average.
    assert "from -$1.14m to $447,777" in page.inner_text("#what-if-text")
    page.click("#undo")
    assert "-$1.14m" in page.inner_text("header")


def test_a_number_out_of_order_is_explained_in_the_page(open_page, coffee):
    page = open_page(Record.of(coffee, draws=200))
    page.click("[data-block=economics]")
    page.click("[data-metric=margin]")
    page.fill("input[name=middle]", "15")
    page.click("text=Recalculate")
    assert "low, middle and high must rise" in page.inner_text("#panel .problem")


def test_text_from_a_record_is_never_run(open_page, data):
    """Reasoning is written by agents that read web pages, so it can hold anything."""
    attack = "</script><img src=x onerror=\"document.title='run'\"><b>bold</b>"
    data["title"] = attack
    data["metrics"][4]["name"] = attack
    for claim in data["claims"]:
        claim["reasoning"] = attack
    data["view"]["blocks"][1]["label"] = attack
    page = open_page(Record.of(Graph.read(data), draws=50))
    page.click("[data-block=economics]")
    page.click("[data-metric=margin]")
    assert attack in page.inner_text("#panel")
    assert page.title() == attack
    assert page.query_selector("img, b") is None


def test_only_web_links_can_be_clicked(open_page, coffee):
    page = open_page(Record.of(coffee, draws=50))
    page.click("[data-metric=roastery_cost]")
    assert page.get_attribute("#panel a", "href") == "https://example.com/quote"
    links = [
        page.evaluate("(url) => sourceView({ url }).querySelector('a')?.href ?? null", url)
        for url in ("https://example.com/", "javascript:alert(1)", "data:text/html,x")
    ]
    assert links == ["https://example.com/", None, None]


def test_a_changed_range_also_moves_the_cases_with_their_own_number(open_page, data):
    entry(data["cases"], "price_war")["changes"][0] = {
        **entry(data["cases"], "price_war")["changes"][0],
        "low": None,
        "middle": None,
        "high": None,
        "fixed_value": 7,
    }
    page = open_page(Record.of(Graph.read(data), draws=50))
    page.click("[data-block=economics]")
    page.click("[data-metric=margin]")
    page.fill("input[name=low]", "7")
    page.fill("input[name=middle]", "11")
    page.fill("input[name=high]", "13")
    page.click("text=Recalculate")
    assert page.evaluate("graph.cases[1].changes[0].fixed_value") == 8


def test_an_empty_field_is_explained(open_page, coffee):
    page = open_page(Record.of(coffee, draws=50))
    page.click("[data-block=economics]")
    page.click("[data-metric=margin]")
    page.fill("input[name=low]", "")
    page.click("text=Recalculate")
    assert "Fill in every field" in page.inner_text("#panel .problem")


def test_a_rejected_claim_is_marked(open_page, data):
    """The default id of a claim is its metric."""
    margin = entry(data["claims"], "margin")
    data["claims"].append({**margin, "id": "cautious", "low": 5, "middle": 8, "high": 10})
    data["settlements"] = [
        {
            "metric": "margin",
            "period": margin["period"],
            "chosen": "cautious",
            "rejected": "margin",
            "reasoning": "Bean prices rose after the report.",
            "set_by": {"kind": "person", "name": "Example owner"},
            "set_on": "2030-01-15",
        }
    ]
    page = open_page(Record.of(Graph.read(data), draws=50))
    page.click("[data-block=economics]")
    page.click("[data-metric=margin]")
    claims = [claim.text_content() for claim in page.query_selector_all("#panel details")]
    [rejected] = [text for text in claims if "Bean prices rose after the report" in text]
    assert "Low 6.00%, Middle 10.0%, High 12.0%" in rejected
    [chosen] = [text for text in claims if "Low 5.00%, Middle 8.00%, High 10.0%" in text]
    assert "not used" not in chosen


def test_the_page_works_with_the_keyboard_and_without_blocks_or_decision(open_page, data):
    """Without a view, every metric without a topic has its own block."""
    for part in ("view", "decision"):
        del data[part]
    for metric in data["metrics"]:
        metric.pop("topic", None)
    page = open_page(Record.of(Graph.read(data), draws=50))
    assert "Draft" in page.inner_text("header")
    page.evaluate("select({ kind: 'metric', id: 'margin' })")
    assert page.query_selector("[data-metric=margin]") is not None
    assert page.evaluate("document.activeElement.id") == "panel"
    page.fill("input[name=middle]", "9")
    page.click("text=Recalculate")
    assert "What-if" in page.inner_text("#what-if-text")
    assert page.evaluate("document.activeElement.id") == "panel"


def test_an_end_without_an_answer_is_shown(open_page, data):
    """At a low margin the root of a negative number is undefined."""
    entry(data["claims"], "money_left")["formula"] = (
        "sqrt(average_money / roastery_cost - 0.83) * roastery_cost"
    )
    page = open_page(Record.of(Graph.read(data), draws=50))
    [(name, first), *_] = rows(page).items()
    assert (name, "Unknown" in first, "no answer if 6.00%" in first) == (
        "Profit margin",
        True,
        True,
    )
    page.click("#panel >> text=Profit margin")
    assert "There is no answer if this is 6.00%." in page.inner_text("#panel")


def rows(page) -> dict[str, str]:
    """The text of every tested assumption, in the order of the page."""
    texts = [row.inner_text() for row in page.query_selector_all("#panel .test")]
    return {text.split("\n")[0]: " ".join(text.split()) for text in texts}


def test_a_warning_says_what_has_to_happen(open_page, coffee):
    page = open_page(Record.of(coffee, draws=50))
    assert "The chain needs a loan. Money left: -$1.14m" in page.inner_text("header")
    assert "with its own money by 2032" in page.inner_text("#panel")
    found = rows(page)
    assert list(found) == ["A rival opens nearby", "Profit margin", "Sales per shop"]
    # 40% yes, and only "no" changes the answer.
    assert "60%" in found["A rival opens nearby"]
    assert "$365,425 if no" in found["A rival opens nearby"]
    assert "No loan needed if the answer is no." in found["A rival opens nearby"]
    assert "$2.44m if 12.0%" in found["Profit margin"]
    # The price war takes 3 points off, so the average margin is 8.86%. The cost needs 9.50%.
    assert "No loan needed if this ends up above 10.6%. We assume 10.0%." in found["Profit margin"]


def test_bars_turn_amber_where_the_answer_changes(open_page, data):
    """At a cost of $17m there is money left, and the same assumptions threaten it from below."""
    entry(data["claims"], "roastery_cost")["value"] = 17
    page = open_page(Record.of(Graph.read(data), draws=50))
    bars = page.evaluate(
        """[...document.querySelectorAll("#panel .test")].map((test) => {
          const box = (name) => test.querySelector(`.track ${name}`)?.getBoundingClientRect();
          const name = test.querySelector(".link-button").textContent;
          const line = box(".zone.other").right;
          return [name, box(".bar.other")?.right ?? null, box(".bar.same").left, line];
        })"""
    )
    [margin] = [bar for bar in bars if bar[0] == "Profit margin"]
    _, amber_ends, grey_starts, line = margin
    assert amber_ends == pytest.approx(line, abs=0.5)
    assert grey_starts == pytest.approx(line, abs=0.5)
    assert "The chain needs a loan if this ends up below" in rows(page)["Profit margin"]


def test_an_assumption_without_effect_has_no_bar(open_page, data):
    entry(data["claims"], "money_left").update(formula="average_money * 0 + savings")
    page = open_page(Record.of(Graph.read(data), draws=50))
    assert "Profit margin" in page.inner_text("#panel").split("No effect on the answer")[1]
    assert rows(page)["Profit margin"] == "Profit margin"
    page.click("#panel >> text=Profit margin")
    assert "stays the same, whatever this turns out to be" in page.inner_text("#panel")


def test_an_assumption_that_hardly_matters_has_no_warning(open_page, data):
    entry(data["claims"], "margin").update(low=9.99, high=10.01)
    page = open_page(Record.of(Graph.read(data), draws=50))
    text = page.inner_text("#panel")
    assert text.index("Unlikely to change it on its own") < text.index("Profit margin")
    assert "Under 1%" in rows(page)["Profit margin"]
    assert "We assume" not in rows(page)["Profit margin"]
    page.click("#panel >> text=Profit margin")
    assert "The chance of a different answer is under 1%." in page.inner_text("#panel")
