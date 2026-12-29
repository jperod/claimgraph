"""The Rust core on tiny graphs without reasoning or sources, which only Python asks for.

The page changes numbers without Python, so the core has to refuse impossible ones by itself.
"""

from datetime import date, timedelta
from statistics import NormalDist
from typing import Any

import pytest

from claimgraph import ClaimgraphError, engine

TODAY = {"end": "2030-01-15"}


def graph(claims: dict[str, Any], *, decision: str | None = None, **rest: Any) -> dict[str, Any]:
    """Every claim is a formula, a certain number, or the fields of an uncertain assumption."""

    def unit(content: Any) -> str:
        return "yes/no" if isinstance(content, dict) and "probability" in content else "times"

    def claim(name: str, content: Any) -> dict[str, Any]:
        shared = {"metric": name, "period": TODAY, "unit": unit(content), "kind": "assumption"}
        if isinstance(content, str):
            return {**shared, "kind": "forecast", "formula": content}
        return {**shared, **(content if isinstance(content, dict) else {"fixed_value": content})}

    metrics = [
        {"id": name, "name": name, "unit": unit(content)} for name, content in claims.items()
    ]
    if decision:
        rest["decision"] = {"metric": decision, "above": 0}
    return {
        "title": "Tiny",
        "as_of": TODAY["end"],
        "metrics": metrics,
        "claims": [claim(name, content) for name, content in claims.items()],
        **rest,
    }


def calculate(data: dict[str, Any], draws: int = 1) -> dict[str, Any]:
    return engine.calculate(data, draws=draws, seed=1)


def value(results: dict[str, Any], metric: str) -> float:
    return results["metrics"][metric]["periods"][0]["value"]


def checks(data: dict[str, Any]) -> list[tuple[str, str]]:
    return [(problem.check, problem.object) for problem in engine.check(data)]


def cases(*changes: dict[str, float]) -> list[dict[str, Any]]:
    """Equally likely cases, each with its own fixed numbers."""
    return [
        {
            "id": f"case_{number}",
            "name": f"Case {number}",
            "weight": 1 / len(changes),
            "changes": [{"metric": name, "fixed_value": to} for name, to in change.items()],
        }
        for number, change in enumerate(changes)
    ]


UNCERTAIN = {"low": -10, "middle": 2, "high": 10}


class TestGoalSeek:
    def rejected(self, claims: dict[str, Any]) -> bool:
        with pytest.raises(ClaimgraphError, match="goal_seek finds no answer"):
            calculate(graph(claims))
        return True

    def test_a_jump_past_the_goal_is_not_an_answer(self):
        """At x = b the value jumps from below zero to far above 100. It only falls to 100 later."""
        seek = "goal_seek(x, value, goal, 0, 1)"
        claims = {"a": 200, "b": 0.05, "x": 0.1, "goal": 100}
        assert self.rejected({**claims, "value": "a / (x - b)", "answer": seek})

    def test_an_undefined_bound_is_not_an_answer(self):
        seek = "goal_seek(x, value, goal, -1, 10)"
        assert self.rejected({"x": 1, "goal": 3, "value": "ln(x)", "answer": seek})

    def test_an_input_without_effect_has_no_answer(self):
        seek = "goal_seek(x, value, goal, 0, 8)"
        assert self.rejected({"x": 1, "goal": 3, "value": "3 + 0 * x", "answer": seek})

    def test_a_case_without_an_answer_gets_the_bound_on_its_side(self):
        """With a negative number on top, 0.8 comes closest to the goal, but from the wrong side."""
        claims = {"a": 10, "x": 0.1, "goal": 100, "value": "a / (x + 0.07)"}
        claims["answer"] = "goal_seek(x, value, goal, -0.06, 0.8)"
        results = calculate(graph(claims, cases=cases({}, {"a": -5})))
        assert results["metrics"]["answer"]["periods"][0]["by_case"] == [
            pytest.approx(0.03),
            -0.06,
        ]
        assert results["unsolved"]["answer"]["cases"] == ["Case 1"]

    def test_a_draw_without_an_answer_counts_once(self):
        """Two periods without an answer in one draw are still one draw."""
        days = [{"start": f"2030-01-{day}", "end": f"2030-01-{day}"} for day in (14, 15)]
        seek = "goal_seek(x, value, goal, 0, 1)"
        data = graph({"x": 1, "goal": 9, "value": "x + u", "u": UNCERTAIN, "answer": seek})
        data["timeline"] = {"first_index": 0, "periods": days}
        data["claims"][-1]["period"] = days
        data["cases"] = cases({}, {})
        assert calculate(data, draws=100)["unsolved"]["answer"]["draws"] <= 100

    def test_three_levels_are_refused(self):
        """Each level takes 30 times as long as the one before."""
        claims: dict[str, Any] = {"x": 1, "y": 1, "z": 1, "goal": 3}
        claims["a"] = "goal_seek(x, x_y_z, goal, 0, 9)"
        claims["x_y_z"] = "x * y * z"
        claims["b"] = "goal_seek(y, a, goal, 0.1, 9)"
        assert checks(graph(claims)) == []
        claims["c"] = "goal_seek(z, b, goal, 0.1, 9)"
        assert checks(graph(claims)) == [("unreadable_formula", "c (2030-01-15)")]


class TestBreakTest:
    def outcomes(self, claims: dict[str, Any], **rest: Any) -> dict[str, Any]:
        results = calculate(graph(claims, decision="answer", **rest))
        return {test["id"]: test for test in results["break_test"]}

    def test_uncertainty_outside_the_main_case_counts(self):
        claims = {"x": UNCERTAIN, "answer": "across_cases(x)"}
        test = self.outcomes(claims, cases=cases({"x": 2}, {}))["x"]
        assert (test["low"], test["middle"], test["high"]) == pytest.approx((-10, 2, 10))
        assert (test["decision_at_low"], test["decision_at_high"]) == pytest.approx((-4, 6))
        assert test["flips_answer"]

    def test_a_yes_or_no_assumption_is_tried_at_both_answers(self):
        test = self.outcomes({"approved": {"probability": 0.4}, "answer": "approved - 0.3"})[
            "approved"
        ]
        assert (test["decision_at_low"], test["decision_at_high"]) == pytest.approx((-0.3, 0.7))
        assert test["break_even_value"] == pytest.approx(0.3)

    @pytest.mark.parametrize(
        "claims",
        [
            {"x": {"low": -1, "middle": 1, "high": 4}, "answer": "across_cases(sqrt(x))"},
            {
                "x": {"low": 1, "middle": 10, "high": 12},
                "rate": 1,
                "goal": 20,
                "value": "rate * x",
                "answer": "goal_seek(rate, value, goal, 0, 3)",
            },
        ],
        ids=["an undefined formula", "a goal seek that fails"],
    )
    def test_a_decision_without_an_answer_is_shown(self, claims):
        test = self.outcomes(claims)["x"]
        assert test["decision_at_low"] is None
        assert test["flips_answer"]
        assert test["break_even_value"] is None

    def test_the_nearest_change_of_the_answer_is_found(self):
        """The answer is yes from -0.2 to 0.5, and the two changes lie in the same search step."""
        claims = {
            "x": {"curve": {"kind": "normal", "mean": 0, "standard_deviation": 2}},
            "answer": "(x + 0.5) * (0.2 - x)",
        }
        assert self.outcomes(claims)["x"]["break_even_value"] == pytest.approx(0.2)


class TestNumbers:
    def test_causes_also_drive_yes_or_no_assumptions(self):
        """Two coins that hang completely on the same cause always fall the same way."""
        coin = {"probability": 0.5, "driven_by": {"weather": 1.0}}
        claims = {
            "rain": coin,
            "clouds": coin,
            "sun": {"probability": 0.5},
            "both": "rain * clouds",
        }
        claims["other"] = "rain * sun"
        data = graph(claims, causes=[{"id": "weather"}])
        metrics = calculate(data, draws=20_000)["metrics"]
        averages = {name: metrics[name]["periods"][0]["spread"]["average"] for name in metrics}
        assert averages["both"] == averages["rain"] == pytest.approx(0.5, abs=0.02)
        assert averages["other"] == pytest.approx(0.25, abs=0.02)

    @pytest.mark.parametrize("alpha, beta", [(0.2, 2.6), (2.6, 0.2), (1.3, 3.1), (3.6, 7.2)])
    def test_every_beta_curve_can_be_calculated(self, alpha, beta):
        """At some points both sides of these curves look like the harder one to calculate."""
        curve = {"kind": "beta", "alpha": alpha, "beta": beta}
        spread = calculate(graph({"x": {"curve": curve}}), draws=20_000)["metrics"]["x"]["periods"][
            0
        ]
        assert spread["spread"]["average"] == pytest.approx(alpha / (alpha + beta), abs=0.01)

    @pytest.mark.parametrize(
        "formula",
        [
            "max(ln(x), 0)",
            "min(5, exp(1000))",
            "1 / (1 / (x + 1))",
            "if(ln(x) > 0, 1, 2)",
            "(1 / (x + 1)) ^ 0",
            "1 ^ ln(x)",
            "exp(ln(x + 1))",
            "1 / exp(1000 + x)",
        ],
    )
    def test_an_undefined_step_is_never_hidden(self, formula):
        with pytest.raises(ClaimgraphError, match="no_finite_result"):
            calculate(graph({"x": -1, "answer": formula}))

    def test_only_the_chosen_side_of_a_condition_must_be_defined(self):
        assert value(calculate(graph({"x": -1, "answer": "if(x > 0, ln(x), 7)"})), "answer") == 7

    def test_a_condition_on_a_yes_or_no_takes_the_likelier_side(self):
        """The main case holds the chance itself. 2% is no yes, although it isn't zero."""
        for chance, wanted in [(0.02, 200), (0.98, 100)]:
            claims = {"rival": {"probability": chance}, "answer": "if(rival, 100, 200)"}
            results = calculate(graph(claims), draws=1_000)
            assert value(results, "answer") == wanted
            spread = results["metrics"]["answer"]["periods"][0]["spread"]
            assert spread["average"] == pytest.approx(200 - 100 * chance, abs=2)

    def test_a_number_is_not_a_condition(self):
        for condition in ("x", "x - 1", "min(x, 0)", "1 - x"):
            wanted = [("unreadable_formula", "answer")]
            assert checks(graph({"x": 3, "answer": f"if({condition}, 1, 2)"})) == wanted
        assert checks(graph({"x": 3, "answer": "if((x > 1) * (x < 5), 1, 2)"})) == []

    def test_a_number_exactly_at_the_line_is_not_above_it(self):
        """7 x 0.01 / 0.01 is 7.000000000000001."""
        data = graph({"answer": 1}, decision="answer")
        data["metrics"][0]["unit"] = data["claims"][0]["unit"] = "percent"
        for tenths in range(1, 1_000):
            data["claims"][0]["fixed_value"] = data["decision"]["above"] = tenths / 10
            assert not calculate(data, draws=1)["decision"]["is_above"]
        data["decision"]["above"] = 99.8999999
        assert calculate(data, draws=1)["decision"]["is_above"]

    def test_the_normal_curve_matches_the_standard_library(self):
        for x in (-40, -3, -1.2816, 0, 0.5, 2, 40):
            wanted = pytest.approx(NormalDist().cdf(x), abs=1e-14)
            assert value(calculate(graph({"answer": f"normal_cdf({x})"})), "answer") == wanted


class TestRefusals:
    def test_probabilities_and_weights_lie_between_0_and_1(self):
        event = {"id": "war", "name": "War", "probability": 40}
        weights = [
            {"event": "war", "if_yes": 1.5, "if_no": 0},
            {"event": "war", "if_yes": -0.5, "if_no": 1},
        ]
        by_answer = [
            {"id": f"case_{number}", "name": "A case", "weight": weight}
            for number, weight in enumerate(weights)
        ]
        data = graph({"x": 1}, events=[event], cases=by_answer)
        wanted = [("outside_limits", name) for name in ("war", "case_0", "case_1")]
        assert checks(data) == wanted

    def test_links_between_causes_must_fit_together(self):
        """If p and q always move together, r can't follow one and oppose the other."""
        links = [(("p", "q"), 1.0), (("p", "r"), 0.5), (("q", "r"), -0.9)]
        data = graph(
            {"x": 1},
            causes=[{"id": name} for name in "pqr"],
            cause_links=[{"between": pair, "correlation": by} for pair, by in links],
        )
        assert checks(data) == [("impossible_causes", "cause_links")]
        data["cause_links"][2]["correlation"] = 0.5
        assert checks(data) == []

    def test_nothing_may_be_there_twice(self):
        change = {"metric": "x", "fixed_value": 2}
        event = {"id": "war", "name": "War", "probability": 0.5}
        case = {"id": "main", "name": "Main", "weight": 0.5, "changes": [change, change]}
        data = graph(
            {"x": 1},
            causes=[{"id": "p"}, {"id": "p"}, {"id": "q"}],
            cause_links=[
                {"between": ["p", "q"], "correlation": 0.9},
                {"between": ["q", "p"], "correlation": -0.9},
            ],
            events=[event, event],
            cases=[case, {**case, "changes": []}],
            view={"blocks": [{"id": "a", "label": "A", "metrics": []}] * 2},
        )
        twice = ["'war'", "case 'main'", "cause 'p'", "block 'a'", "change to 'x' by 'main'"]
        assert checks(data) == [("duplicate", name) for name in [*twice, "q and p"]]

    def test_a_metric_and_an_event_need_different_ids(self):
        """The break test lists both, so a shared id would mark the wrong one."""
        event = {"id": "x", "name": "War", "probability": 0.5}
        assert checks(graph({"x": 1}, events=[event])) == [("duplicate", "'x'")]

    def test_a_probability_needs_a_yes_or_no_metric(self):
        data = graph({"x": {"probability": 0.5}})
        data["metrics"][0]["unit"] = data["claims"][0]["unit"] = "times"
        assert checks(data) == [("unit_mismatch", "x")]

    def test_the_cases_show_a_known_metric(self):
        data = graph({"x": 1}, view={"blocks": [], "cases_show": "y"})
        assert checks(data) == [("unclear_view", "cases_show")]

    def test_a_range_may_end_exactly_at_a_limit(self):
        """The curve through the three numbers is a rounding error away from them."""
        for low, middle, high in [(1, 8, 20), (0.7, 3, 9), (0.1, 0.4, 0.8)]:
            data = graph({"x": {"low": low, "middle": middle, "high": high}})
            data["metrics"][0].update(scale="positive", lowest=low, highest=high, unit="percent")
            data["claims"][0]["unit"] = "percent"
            assert checks(data) == []
            data["metrics"][0]["highest"] = 0.99 * high
            assert checks(data) == [("outside_limits", "x (2030-01-15)")]

    def test_an_average_over_cases_does_not_mix_with_one_case(self):
        """The result would differ by case, but only the main case would be shown."""
        claims = {"x": UNCERTAIN, "factor": 1, "mean": "across_cases(x)", "answer": "mean * factor"}
        by_case = cases({}, {"factor": 3})
        assert checks(graph(claims, cases=by_case)) == [("mixes_cases", "answer (2030-01-15)")]
        claims["answer"] = "across_cases(mean * factor)"
        assert checks(graph(claims, cases=by_case)) == []

    def test_a_calculated_value_keeps_to_the_limits(self):
        data = graph({"x": 1, "answer": "x + 0.3"})
        data["metrics"][1]["scale"] = "share"
        with pytest.raises(ClaimgraphError, match=r"outside_limits.*answer.*1.3 times is outside"):
            calculate(data)

    def test_a_share_keeps_to_its_scale(self):
        data = graph({"x": 1.3})
        data["metrics"][0]["scale"] = "share"
        assert checks(data) == [("outside_limits", "x (2030-01-15)")]

    def test_a_number_that_no_computer_can_hold_is_refused(self):
        formula = f"goal_seek(x, y, z, 0, {'9' * 310})"
        claims = {"x": 1, "y": "2 * x", "z": 4, "answer": formula}
        assert checks(graph(claims)) == [("unreadable_formula", "answer")]

    def test_a_graph_has_a_largest_number_of_steps(self):
        """80 sums over 900 periods, in 900 periods, once took all memory."""
        first = date(2000, 1, 1)
        periods = [
            {"start": str(first + timedelta(day)), "end": str(first + timedelta(day))}
            for day in range(900)
        ]
        data = graph({"x": 1, "answer": " + ".join(["sum(x[0..899])"] * 80)})
        data["timeline"] = {"first_index": 0, "periods": periods}
        for claim in data["claims"]:
            claim["period"] = periods
        data["claims"][0]["fixed_value"] = [1] * 900
        assert [check for check, _ in checks(data)] == ["too_large"]
        data["claims"][1]["formula"] = "sum(x[0..899])"
        assert checks(data) == []

    def test_python_uses_no_seed_that_the_page_would_round(self):
        for seed, is_allowed in [(2**53 - 1, True), (2**53, False)]:
            if is_allowed:
                assert engine.calculate(graph({"x": 1}), draws=1, seed=seed)["seed"] == seed
            else:
                with pytest.raises(ValueError, match="the seed must be"):
                    engine.calculate(graph({"x": 1}), draws=1, seed=seed)

    def test_a_metric_cannot_be_called_t(self):
        assert checks(graph({"t": 0.25})) == [("unreadable_formula", "t")]

    @pytest.mark.parametrize(
        "formula", ["(" * 60 + "x" + ")" * 60, " + ".join(["x"] * 600), "-" * 5_000 + "x"]
    )
    def test_formulas_have_a_largest_size(self, formula):
        """Without one, reading them could use up the browser's memory for calls."""
        assert checks(graph({"x": 1, "answer": formula})) == [("unreadable_formula", "answer")]

    @pytest.mark.parametrize("draws", [0, 10**12])
    def test_the_number_of_draws_has_limits(self, draws):
        with pytest.raises(ValueError, match="draws must be from 1 to 1000000"):
            calculate(graph({"x": 1}), draws=draws)

    def test_a_million_draws_fit_a_small_graph_but_not_a_large_one(self):
        """Every draw of every number that varies stays in memory."""
        uncertain = {"low": 1, "middle": 2, "high": 3}
        average = calculate(graph({"x": uncertain}), draws=1_000_000)["metrics"]["x"]["periods"][0]
        assert average["spread"]["average"] == pytest.approx(2, abs=0.01)
        large = graph({f"x{number}": uncertain for number in range(250)})
        with pytest.raises(ClaimgraphError) as refused:
            calculate(large, draws=1_000_000)
        assert str(refused.value) == (
            "[too_many_draws] graph: 1000000 draws of 250 numbers would need 2.0 GB of memory. "
            "Use at most 500000 draws."
        )
        assert calculate(large, draws=1_000)

    def test_a_settlement_must_name_two_claims(self):
        settlement = {"metric": "x", "period": TODAY, "chosen": "x", "rejected": "x"}
        data = graph({"x": 1}, settlements=[settlement])
        assert checks(data) == [("conflicting_claims", "x (2030-01-15)")]
        settlement["rejected"] = "other"
        assert checks(data) == [("missing_input", "x (2030-01-15)")]


def test_the_latest_period_is_the_one_that_ends_last():
    """A single day has no start, but that does not make it the earliest."""
    data = graph({"x": 1})
    year = {"start": "2029-01-01", "end": "2029-12-31"}
    data["claims"].append({**data["claims"][0], "kind": "fact", "period": year, "value": 2})
    assert calculate(data)["metrics"]["x"]["kind"] == "assumption"
