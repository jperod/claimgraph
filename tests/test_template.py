"""A template keeps a method the same from one project to the next."""

from dataclasses import replace

import pytest

from claimgraph import Actual, ClaimgraphError, Graph, Period, Template
from conftest import entry

INPUTS = {"margin", "sales_per_shop", "savings", "roastery_cost", "shop_growth"}


@pytest.fixture
def template(coffee) -> Template:
    def is_method(claim) -> bool:
        return claim.kind == "forecast" or claim.metric == "profit_kept"

    return Template(
        name="coffee-method",
        metrics=coffee.metrics,
        claims=[claim for claim in coffee.claims if is_method(claim)],
        causes=coffee.causes,
        timeline=coffee.timeline,
    )


@pytest.fixture
def project(coffee) -> dict:
    """What the roastery adds to the method."""
    return {
        "title": coffee.title,
        "as_of": coffee.as_of,
        "claims": [c for c in coffee.claims if c.metric in INPUTS or c.kind == "fact"],
        "events": coffee.events,
        "cases": coffee.cases,
        "decision": coffee.decision,
    }


def test_a_filled_template_calculates_like_the_original(coffee, template, project):
    graph = template.fill(**project)
    assert template.verify(graph) == []
    assert graph.calculate(draws=1).decision == coffee.calculate(draws=1).decision


def test_every_missing_input_is_named(template, project):
    project["claims"] = [c for c in project["claims"] if c.metric not in ("margin", "savings")]
    problems = template.fill(**project).check()
    named = {word for p in problems for word in ("margin", "savings") if f"'{word}'" in str(p)}
    assert {p.check for p in problems} == {"missing_input"}
    assert named == {"margin", "savings"}


def test_a_project_cannot_replace_a_formula(coffee, template, project):
    project["claims"] = [*project["claims"], *coffee.claims_for("money_left")]
    with pytest.raises(ClaimgraphError, match=r"\[template_changed\] money_left: the template"):
        template.fill(**project)


def test_an_edited_file_does_not_pass_as_the_method(template, project):
    graph = template.fill(**project)
    data = graph.to_json()
    entry(data["claims"], "own_money")["formula"] = "savings + sum(profit[1..2]) * profit_kept"
    [problem] = template.verify(Graph.read(data))
    assert (problem.check, problem.object) == ("template_changed", "own_money")


def test_a_settlement_cannot_overrule_the_method(coffee, template, project):
    graph = template.fill(**project)
    data = graph.to_json()
    [rule] = [c for c in data["claims"] if c["metric"] == "profit_kept"]
    data["claims"].append({**rule, "id": "generous_rule", "fixed_value": 80})
    data["settlements"] = [
        {
            "metric": "profit_kept",
            "period": rule["period"],
            "chosen": "generous_rule",
            "rejected": "profit_kept",
            "reasoning": "It looks better.",
            "set_by": {"kind": "agent", "name": "careless"},
            "set_on": "2030-01-15",
        }
    ]
    [problem] = template.verify(Graph.read(data))
    assert (problem.check, problem.object) == ("template_changed", "profit_kept")


def test_a_project_can_explain_an_input_with_its_own_formula(coffee, template, project):
    """How a plain assumption is later replaced by what causes it."""
    [margin] = coffee.claims_for("margin")
    beans = coffee.metric("margin").model_copy(update={"id": "bean_cost", "name": "Cost of beans"})
    cost = margin.model_copy(update={"metric": "bean_cost", "low": 28, "middle": 30, "high": 34})
    [left] = coffee.claims_for("money_left")
    formula = left.model_copy(
        update={"metric": "margin", "unit": "percent", "formula": "0.4 - bean_cost"}
    )
    project["claims"] = [c for c in project["claims"] if c.metric != "margin"] + [cost, formula]
    project["cases"] = [case.model_copy(update={"changes": []}) for case in project["cases"]]
    graph = template.fill(**project, metrics=[beans])
    assert template.verify(graph) == []
    assert graph.calculate(draws=1).value("margin") == pytest.approx(10)


def test_a_case_cannot_change_a_fixed_choice(template, project):
    war = project["cases"][1]
    changed = war.changes[0].model_copy(update={"metric": "profit_kept", "fixed_value": 80})
    project["cases"] = [project["cases"][0], war.model_copy(update={"changes": [changed]})]
    with pytest.raises(ClaimgraphError, match=r"\[template_changed\] profit_kept"):
        template.fill(**project)


def test_what_happened_replaces_a_forecast_but_not_a_rule(coffee, template, project):
    """Sales are reported at the end of the year. How much profit may be spent is a rule."""
    [cost] = coffee.claims_for("roastery_cost")

    def actual(metric: str, unit: str, period) -> Actual:
        content = cost.model_dump() | {"kind": "actual", "metric": metric, "unit": unit}
        return Actual.model_validate(content | {"period": period})

    first_year = coffee.timeline.periods[1]
    sales = actual("sales", "USD", first_year)
    later = {"as_of": first_year.end}
    graph = template.fill(**{**project, **later, "claims": [*project["claims"], sales]})
    assert template.verify(graph) == []

    [money] = coffee.claims_for("own_money")
    own_rule = actual("own_money", "USD million", money.period)
    with pytest.raises(ClaimgraphError, match=r"\[template_changed\] own_money"):
        template.fill(**{**project, "claims": [*project["claims"], own_rule]})


def test_the_timeline_belongs_to_the_method(template, project):
    """`shops[1]` would otherwise mean another year."""
    graph = template.fill(**project)
    shifted = graph.timeline.model_copy(update={"first_index": 1})
    [problem] = template.verify(graph.model_copy(update={"timeline": shifted}))
    assert (problem.check, problem.object) == ("template_changed", "timeline")


def test_a_method_has_the_same_stamp_in_every_year(template):
    """Graphs with one stamp can be compared. Moving a formula to another period changes it."""

    def later(period: Period) -> Period:
        def year(day):
            return day and day.replace(year=day.year + 1)

        return Period(start=year(period.start), end=year(period.end))

    def moved(claim):
        periods = [later(period) for period in claim.periods]
        return claim.model_copy(update={"period": periods})

    claims = [moved(claim) for claim in template.claims]
    assert replace(template, claims=claims).stamp != template.stamp
    periods = [later(period) for period in template.timeline.periods]
    timeline = template.timeline.model_copy(update={"periods": periods})
    assert replace(template, claims=claims, timeline=timeline).stamp == template.stamp


def test_shared_beliefs_can_complete_a_template(coffee, template, project):
    """The project leaves out the cost, and a graph that all projects share has it."""
    [cost] = coffee.claims_for("roastery_cost")
    metric = coffee.metric("roastery_cost").model_copy(update={"scope": "world"})
    method = replace(
        template, metrics=[metric if m.id == metric.id else m for m in template.metrics]
    )
    project["claims"] = [c for c in project["claims"] if c.metric != "roastery_cost"]
    day = coffee.as_of
    shared = Graph(title="World", as_of=day, metrics=[metric], claims=[cost])
    graph = method.fill(**project)
    assert {p.check for p in graph.check()} == {"missing_input"}
    joined = graph.with_shared(shared)
    assert joined.check() == method.verify(joined) == []
    assert joined.with_shared(shared) == joined
