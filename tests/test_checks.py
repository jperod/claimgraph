"""Every check rejects a real mistake, and tells an agent what to correct."""

from collections.abc import Callable
from typing import Any

import pytest

from claimgraph import ClaimgraphError, Graph
from conftest import entry

Data = dict[str, Any]


def problems_after(data: Data, mistake: Callable[[Data], Any]) -> list[str]:
    mistake(data)
    try:
        return [str(problem) for problem in Graph.read(data).check()]
    except ClaimgraphError as error:
        return [str(problem) for problem in error.problems]


def claim(data: Data, metric: str) -> Data:
    return entry(data["claims"], metric)


def copy_claim(data: Data, metric: str, **changes: Any) -> None:
    data["claims"].append({**claim(data, metric), **changes})


def test_the_example_has_no_problems(coffee):
    assert coffee.check() == []


MISTAKES = {
    "no reasoning": (
        lambda d: claim(d, "margin").pop("reasoning"),
        "[missing_field] margin: 'reasoning' is missing. Fill in 'reasoning'.",
    ),
    "no author": (
        lambda d: claim(d, "margin").pop("set_by"),
        "[missing_field] margin: 'set_by' is missing. Fill in 'set_by'.",
    ),
    "a judgment without a source or an excuse": (
        lambda d: claim(d, "margin").pop("why_no_source"),
        "[missing_source] margin: it is a judgment without a source. "
        "Add a source, or fill in 'why_no_source'.",
    ),
    "sourced without a source": (
        lambda d: claim(d, "roastery_cost").update(sources=[]),
        "[missing_source] roastery_cost: it is 'sourced' but has no source. "
        "Add a source, or call it a judgment.",
    ),
    "a source that did not exist yet": (
        lambda d: claim(d, "roastery_cost")["sources"][0].update(published_on="2030-02-01"),
        "[source_too_late] roastery_cost: a source from 2030-02-01 could not be known on "
        "2030-01-15. Use a source published by then.",
    ),
    "a list where names with values belong": (
        lambda d: claim(d, "margin").update(driven_by=["economy"]),
        "[invalid_field] margin: 'driven_by': input should be a valid dictionary. "
        'Write it as {"name": value}.',
    ),
    "a range out of order": (
        lambda d: claim(d, "margin").update(low=11),
        "[range_out_of_order] margin: low 11, middle 10 and high 12 don't rise. "
        "Order them. Use 'fixed_value' for a number that doesn't vary.",
    ),
    "a margin above 100%": (
        lambda d: claim(d, "margin").update(high=120),
        "[outside_limits] margin (2030-01-15): 120 percent is outside the metric's limits. "
        "Correct the value, or the limits if they are wrong.",
    ),
    "a probability entered as a percentage": (
        lambda d: d["events"][0].update(probability=40),
        "[outside_limits] rival_enters: 'probability': input should be less than or equal to 1. "
        "Correct 'probability'.",
    ),
    "a forecast typed in by hand": (
        lambda d: claim(d, "own_money").update(value=20),
        "[result_typed_in] own_money: a forecast can't be given 'value' by hand. "
        "Give it a formula, or make it an Assumption.",
    ),
    "a misspelt field": (
        lambda d: claim(d, "margin").update(hihg=13),
        "[invalid_field] margin: 'hihg': extra inputs are not permitted. Correct 'hihg'.",
    ),
    "a percentage entered as a fraction": (
        lambda d: claim(d, "margin").update(unit="fraction"),
        "[unit_mismatch] margin: it is in 'fraction', but the metric is in 'percent'. "
        "Convert the value to 'percent'.",
    ),
    "adding dollars to shops": (
        lambda d: claim(d, "sales").update(formula="shops[t] + sales_per_shop"),
        "[unit_mismatch] sales: it adds or subtracts 'shop' and 'USD per shop'. "
        "Convert one side first.",
    ),
    "a formula that gives another unit": (
        lambda d: claim(d, "sales").update(formula="shops[t] * margin"),
        "[unit_mismatch] sales: the formula gives 'shop', but the metric needs 'USD'. "
        "Correct the formula or the unit.",
    ),
    "a formula that can't be read": (
        lambda d: claim(d, "sales").update(formula="shops[t] * * margin"),
        "[unreadable_formula] sales: expected a number or a metric before '*'. "
        "Correct the formula.",
    ),
    "an unknown metric in a formula": (
        lambda d: claim(d, "sales").update(formula="stores[t] * sales_per_shop"),
        "[missing_input] sales (2030-01-01 to 2030-12-31): metric 'stores' doesn't exist. "
        "Add the missing claim, or correct the formula.",
    ),
    "a loop": (
        lambda d: claim(d, "sales").update(formula="profit[t] / margin"),
        "[loop] profit (2030-01-01 to 2030-12-31): it depends on itself: "
        "profit (2030-01-01 to 2030-12-31) -> sales (2030-01-01 to 2030-12-31) -> "
        "profit (2030-01-01 to 2030-12-31). "
        "Break the loop, for example by using the previous period.",
    ),
    "weights that miss 100% for one answer": (
        lambda d: (
            d["cases"][0]["weight"].update(if_yes=0.3),
            d["events"][0].update(probability=0),
        ),
        "[weights_not_100] cases: the weights add up to 110.00% if 'rival_enters' is yes. "
        "Change the weights so that they add up to 100%.",
    ),
    "two claims for one number": (
        lambda d: copy_claim(d, "margin", id="another_margin"),
        "[conflicting_claims] margin (2030-01-15): 2 claims cover it: 'margin', 'another_margin'. "
        "Add a Settlement that chooses one and says why. Give each claim its own id first.",
    ),
    "the same metric under another name": (
        lambda d: d["metrics"].append({**entry(d["metrics"], "sales"), "id": "sales_total"}),
        "[similar_metric_exists] sales_total: 'Sales' has the same words as metric 'sales'. "
        "Use 'sales', or say in distinct_from how the two differ.",
    ),
    "a case that changes a fact": (
        lambda d: d["cases"][1]["changes"][0].update(metric="roastery_cost"),
        "[missing_input] case 'price_war': it changes 'roastery_cost', which is not an assumption. "
        "Change an assumption instead. Facts and forecasts can't differ by case.",
    ),
    "causes that explain more than everything": (
        lambda d: (
            d["causes"].append({"id": "weather", "name": "Weather", "definition": "Heat."}),
            claim(d, "margin").update(driven_by={"economy": 0.9, "weather": 0.9}),
        ),
        "[impossible_causes] margin: its causes explain 162% of its variation. "
        "Lower the strengths in driven_by until they explain at most 100%.",
    ),
    "a block with an unknown metric": (
        lambda d: d["view"]["blocks"][0]["metrics"].append("coffee_beans"),
        "[unclear_view] growth: metric 'coffee_beans' doesn't exist. "
        "Correct the name, or remove it.",
    ),
    "a fact from the future": (
        lambda d: claim(d, "roastery_cost").update(period={"end": "2030-06-30"}),
        "[fact_too_late] roastery_cost: its period ends on 2030-06-30, so it could not be "
        "known on 2030-01-15. Correct the period, or make it an assumption.",
    ),
    "a belief about the world under a local name for it": (
        lambda d: d["metrics"].append(
            {**entry(d["metrics"], "margin"), "id": "margins", "name": "World", "scope": "world"}
        ),
        "[similar_metric_exists] margins: 'margins' has the same words as metric 'margin'. "
        "Use 'margin', or say in distinct_from how the two differ.",
    ),
    "a source that is not a link": (
        lambda d: claim(d, "roastery_cost")["sources"][0].update(url="see the report"),
        "[invalid_field] roastery_cost, sources[0]: 'url': input should be a valid URL, relative "
        "URL without a base. Correct 'url'.",
    ),
    "a broken character": (
        lambda d: d["metrics"][0].update(topic="\ud800"),
        "[invalid_field] shops: 'topic': input should be a valid string, unable to parse raw data "
        "as a unicode string. Correct 'topic'.",
    ),
    "a timeline that goes on after the last date of the calendar": (
        lambda d: d["timeline"]["periods"][-2].update(end="9999-12-31"),
        "[invalid_field] graph: the period after 9999-12-31 doesn't start the next day. "
        "List the periods in order, without gaps.",
    ),
    "a decision about an unknown metric": (
        lambda d: d["decision"].update(metric="margins"),
        "[missing_input] decision: metric 'margins' doesn't exist. Name a metric with one value.",
    ),
}


@pytest.mark.parametrize("name", MISTAKES)
def test_mistake_is_explained(data, name):
    mistake, message = MISTAKES[name]
    assert problems_after(data, mistake) == [message]


def test_all_problems_are_listed_at_once(data):
    def two_mistakes(d: Data) -> None:
        claim(d, "margin").pop("reasoning")
        claim(d, "savings").pop("set_on")

    assert len(problems_after(data, two_mistakes)) == 2


def test_a_result_that_is_not_a_number_is_refused(data):
    claim(data, "money_left").update(formula="average_money / (savings - savings) * savings")
    with pytest.raises(ClaimgraphError, match=r"no_finite_result.*money_left.*divides by zero"):
        Graph.read(data).calculate(draws=1)
