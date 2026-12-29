"""The numbers, checked by hand on the made-up coffee chain."""

import pytest

from claimgraph import ClaimgraphError, Graph
from claimgraph.engine import format_values
from conftest import entry


def read(data) -> Graph:
    return Graph.read(data)


def test_the_example_matches_a_hand_calculation(coffee):
    results = coffee.calculate()
    # 110 + 121 + 127.05 shops = 358.05 years of one shop, x $1m x 10% = $35.805m profit.
    # Half of it is kept, and $4m is in the bank.
    assert results.value("own_money", case="no_rival") == pytest.approx(21.9025)
    # The same at a margin of 7%.
    assert results.value("own_money", case="price_war") == pytest.approx(16.53175)
    # 40% chance of a rival: 0.4 x 0.2 + 0.6 x 0.9 = 62% for business as usual.
    assert [case.weight for case in results.cases] == pytest.approx([0.62, 0.38])
    average = 0.62 * 21.9025 + 0.38 * 16.53175
    assert results.value("average_money") == pytest.approx(average)
    assert results.value("money_left") == pytest.approx(average - 21)
    assert results.decision is not None and not results.decision.is_above


def test_a_range_comes_back_from_the_draws(coffee):
    sales = coffee.calculate(draws=50_000).spread("sales_per_shop")
    assert sales.percentile_10 == pytest.approx(800_000, rel=0.01)
    assert sales.percentile_50 == pytest.approx(1_000_000, rel=0.01)
    assert sales.percentile_90 == pytest.approx(1_200_000, rel=0.01)


def test_the_same_seed_gives_the_same_numbers(coffee):
    assert coffee.calculate(draws=500, seed=7) == coffee.calculate(draws=500, seed=7)
    assert coffee.calculate(draws=500, seed=7) != coffee.calculate(draws=500, seed=8)


def test_a_new_assumption_does_not_change_the_other_draws(coffee, data):
    """Random numbers belong to a metric, so graphs stay comparable while they grow."""
    data["metrics"].insert(0, {**entry(data["metrics"], "margin"), "id": "tips", "name": "Tips"})
    data["claims"].insert(0, {**entry(data["claims"], "margin"), "metric": "tips"})
    before, after = coffee.calculate(draws=500), read(data).calculate(draws=500)
    assert before.spread("own_money") == after.spread("own_money")


def test_a_shared_cause_widens_the_result(coffee, data):
    """Two things that go wrong together hurt more than two that go wrong on their own."""
    for metric in ("sales_per_shop", "margin"):
        entry(data["claims"], metric)["driven_by"] = {}

    def width(graph: Graph) -> float:
        spread = graph.calculate(draws=50_000).spread("own_money")
        return spread.percentile_90 - spread.percentile_10

    assert width(coffee) > 1.05 * width(read(data))


@pytest.mark.parametrize("strength", [0.0, 0.6, -0.6])
def test_a_sum_of_normal_curves_has_the_width_that_theory_gives(coffee, data, strength):
    """Two curves with standard deviations 3 and 4, linked through one cause."""
    template = entry(data["claims"], "margin")
    for unused in ("low", "middle", "high"):
        del template[unused]
    metric = {
        **entry(data["metrics"], "profit_kept"),
        "unit": "times",
        "lowest": None,
        "highest": None,
    }

    def add(name: str, mean: float, deviation: float, driven_by: float) -> None:
        curve = {"kind": "normal", "mean": mean, "standard_deviation": deviation}
        data["metrics"].append({**metric, "id": name, "name": f"Test {name}"})
        data["claims"].append(
            {
                **template,
                "metric": name,
                "unit": "times",
                "curve": curve,
                "driven_by": {"economy": driven_by},
            }
        )

    data["claims"].remove(template)
    data["claims"].append({**template, "fixed_value": 10, "driven_by": {}})
    data["cases"][1]["changes"] = []
    add("alpha", 10, 3, 0.6)
    add("beta", 20, 4, strength)
    data["metrics"].append({**metric, "id": "total", "name": "Test total"})
    total = {**entry(data["claims"], "money_left"), "metric": "total", "unit": "times"}
    data["claims"].append({**total, "formula": "alpha + beta"})

    spread = read(data).calculate(draws=100_000).spread("total")
    correlation = 0.6 * strength
    deviation = (3**2 + 4**2 + 2 * correlation * 3 * 4) ** 0.5
    assert spread.average == pytest.approx(30, abs=0.05)
    # The 10th and 90th percentiles of a normal curve are 1.2816 deviations from its middle.
    width = (spread.percentile_90 - spread.percentile_10) / 2
    assert width == pytest.approx(1.2816 * deviation, rel=0.01)


def test_an_actual_replaces_the_forecast_of_its_period(data):
    first_year = entry(data["claims"], "sales")["period"][0]
    actual = {
        **entry(data["claims"], "roastery_cost"),
        "kind": "actual",
        "metric": "sales",
        "unit": "USD",
        "period": first_year,
        "value": 90_000_000,
    }
    data["claims"].append(actual)
    data["as_of"] = "2031-01-15"
    results = read(data).calculate(draws=1)
    sales = results.metrics["sales"].periods
    assert [(year.kind, year.value) for year in sales[:2]] == [
        ("actual", 90_000_000),
        ("forecast", pytest.approx(121_000_000)),
    ]
    # The actual moves on to everything that is calculated from it.
    assert results.metrics["profit"].periods[0].value == pytest.approx(9_000_000)


def test_two_beliefs_about_one_number_must_be_settled(data):
    rival = {**entry(data["claims"], "margin"), "id": "cautious_margin"}
    data["claims"].append({**rival, "low": 5, "middle": 8, "high": 10})
    with pytest.raises(ClaimgraphError, match="conflicting_claims"):
        read(data).calculate()

    data["settlements"] = [
        {
            "metric": "margin",
            "period": rival["period"],
            "chosen": "cautious_margin",
            "rejected": "margin",
            "reasoning": "Bean prices rose after the report.",
            "set_by": {"kind": "person", "name": "Example owner"},
            "set_on": "2030-01-15",
        }
    ]
    results = read(data).calculate(draws=1)
    assert results.value("margin", case="no_rival") == pytest.approx(8)
    assert results.value("own_money", case="no_rival") == pytest.approx(4 + 17.9025 * 0.8)


def test_graphs_share_what_is_true_for_all_of_them(coffee, data):
    """The owners' rule is the same for every project, so no graph can have its own."""
    own = entry(data["claims"], "profit_kept")
    metric = {**entry(data["metrics"], "profit_kept"), "scope": "world"}
    world = {
        "title": "World",
        "as_of": data["as_of"],
        "metrics": [metric],
        "claims": [{**own, "fixed_value": 30}],
    }
    data["claims"].remove(own)
    data["metrics"].remove(entry(data["metrics"], "profit_kept"))
    joined = read(data).with_shared(read(world))
    assert joined.calculate(draws=1).value("own_money") == pytest.approx(4 + 35.805 * 0.3)

    problems = coffee.with_shared(read(world)).check()
    assert {problem.check for problem in problems} == {
        "duplicate",
        "conflicting_claims",
    }
    with pytest.raises(ValueError, match="scope 'world'"):
        coffee.with_shared(coffee)


def test_the_break_test_finds_where_the_answer_changes(coffee, data):
    tests = coffee.calculate(draws=1).break_test
    assert {test.id for test in tests} == {"margin", "sales_per_shop", "rival_enters"}
    assert tests == sorted(tests, key=lambda test: -test.swing)
    [sales] = [test for test in tests if test.id == "sales_per_shop"]
    # The $4m in the bank stays the same, and the rest rises in step with the sales per shop.
    average = 0.62 * 21.9025 + 0.38 * 16.53175
    assert sales.break_even_value == pytest.approx(1_000_000 * (21 - 4) / (average - 4))
    assert sales.flips_answer

    data["decision"]["above"] = -90
    assert not any(test.flips_answer for test in read(data).calculate(draws=1).break_test)


class TestGoalSeek:
    """The share of the profit that the chain has to keep to need no loan."""

    @pytest.fixture
    def data(self, data):
        metric = entry(data["metrics"], "profit_kept")
        wanted = {**metric, "id": "share_to_keep", "name": "Share to keep"}
        data["metrics"].append(wanted)
        formula = "goal_seek(profit_kept, own_money, roastery_cost, 0, 1)"
        claim = {
            **entry(data["claims"], "money_left"),
            "metric": "share_to_keep",
            "unit": "percent",
        }
        data["claims"].append({**claim, "formula": formula})
        return data

    def test_finds_the_answer_in_every_case(self, data):
        results = read(data).calculate(draws=1)
        assert results.value("share_to_keep", case="no_rival") == pytest.approx(100 * 17 / 35.805)
        assert results.value("share_to_keep", case="price_war") == pytest.approx(100 * 17 / 25.0635)
        assert results.unsolved == {}

    def test_names_the_cases_without_an_answer(self, data):
        entry(data["claims"], "share_to_keep")["formula"] = (
            "goal_seek(profit_kept, own_money, roastery_cost, 0, 0.6)"
        )
        results = read(data).calculate(draws=100)
        assert results.value("share_to_keep", case="price_war") == pytest.approx(60)
        unsolved = results.unsolved["share_to_keep"]
        assert unsolved.cases == ["Price war"]
        assert 0 < unsolved.draws < 100

    def test_a_decision_needs_an_answer(self, data):
        entry(data["claims"], "share_to_keep")["formula"] = (
            "goal_seek(profit_kept, own_money, roastery_cost, 0, 0.1)"
        )
        data["decision"]["metric"] = "share_to_keep"
        for case in data["cases"]:
            case.pop("changes", None)
        with pytest.raises(ClaimgraphError, match="goal_seek finds no answer between its bounds"):
            read(data).calculate()


def test_numbers_are_written_for_people():
    assert format_values(
        [
            ([4.5], "USD per cup"),
            ([153_625], "USD million"),
            ([-0.65, 2.52], "percentage points"),
            ([0.489], "chance"),
        ]
    ) == ["$4.50 per cup", "$153.6bn", "-0.65 to 2.52 points", "48.9%"]
