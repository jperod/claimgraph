"""A made-up coffee chain, small enough to check by hand.

Can the chain build its own roastery without a loan? The answer rests on two uncertain numbers, one
event and two cases.

    uv run python examples/coffee_chain.py
    uv run claimgraph draw examples/coffee_chain.json --output examples/output/coffee
"""

import json
from datetime import date
from pathlib import Path

from claimgraph import (
    Agent,
    Assumption,
    Block,
    Case,
    Cause,
    Change,
    Decision,
    Event,
    Fact,
    Forecast,
    Graph,
    Metric,
    Period,
    Person,
    Source,
    Timeline,
    View,
    WeightByAnswer,
)

TODAY = date(2030, 1, 15)
TIMELINE = Timeline(
    first_index=0,
    periods=[Period(start=date(y, 1, 1), end=date(y, 12, 31)) for y in range(2029, 2033)],
)
NOW = Period(end=TODAY)
AUTHOR = {"set_by": Agent(name="example-agent"), "set_on": TODAY}
REPORT = Source(
    document="Coffee Chain annual report 2029 (made up)", published_on=date(2030, 1, 10)
)
RULES = Source(document="The owners' rules for new projects (made up)")


def metric(metric_id: str, name: str, unit: str, definition: str, **rest) -> Metric:
    return Metric(
        id=metric_id, name=name, unit=unit, definition=definition, scope="example", **rest
    )


def forecast(metric_id: str, period, unit: str, formula: str, reasoning: str, **rest) -> Forecast:
    return Forecast(
        metric=metric_id,
        period=period,
        unit=unit,
        formula=formula,
        reasoning=reasoning,
        basis="method_default",
        sources=[RULES],
        **{"observable": False, **AUTHOR, **rest},
    )


METRICS = [
    metric("shops", "Shops", "shops", "Shops open at year end.", lowest=0),
    metric(
        "shop_growth", "Growth in shops", "percent", "Change in shops over a year.", lowest=-100
    ),
    metric(
        "sales_per_shop",
        "Sales per shop",
        "USD per shop",
        "Average yearly sales.",
        scale="positive",
    ),
    metric("sales", "Sales", "USD", "Sales of all shops in a year."),
    metric(
        "margin", "Profit margin", "percent", "Profit after tax, as a share of sales.", highest=100
    ),
    metric("profit", "Profit", "USD", "Profit after tax in a year."),
    metric(
        "profit_kept",
        "Profit kept for projects",
        "percent",
        "Profit that stays in the chain, as a share of all profit.",
        lowest=0,
        highest=100,
    ),
    metric("savings", "Savings", "USD million", "Money in the bank today.", lowest=0),
    metric("roastery_cost", "Cost of the roastery", "USD million", "Building and machines."),
    metric("own_money", "Own money by 2032", "USD million", "Savings and the profit kept."),
    metric("average_money", "Average own money", "USD million", "Weighted over all cases."),
    metric("money_left", "Money left", "USD million", "Own money after paying for the roastery."),
    metric("is_enough", "Enough without a loan", "yes/no", "Yes when own money covers the cost."),
]

CLAIMS = [
    Fact(
        metric="shops",
        period=TIMELINE.period(0),
        unit="shops",
        value=100,
        verified=True,
        basis="sourced",
        reasoning="Shop count at the end of 2029.",
        sources=[REPORT],
        **AUTHOR,
    ),
    Assumption(
        metric="shop_growth",
        period=TIMELINE.span(1, 3),
        unit="percent",
        fixed_value=[10, 10, 5],
        basis="sourced",
        reasoning="Leases are signed for the first two years. After that the pace halves.",
        sources=[REPORT],
        **AUTHOR,
    ),
    Assumption(
        metric="sales_per_shop",
        period=NOW,
        unit="USD per shop",
        low=800_000,
        middle=1_000_000,
        high=1_200_000,
        basis="judgment",
        reasoning="The average shop sold for 1.0 million in 2029, with new shops from 0.8 to 1.2.",
        sources=[REPORT],
        driven_by={"economy": 0.6},
        **AUTHOR,
    ),
    Assumption(
        metric="margin",
        period=NOW,
        unit="percent",
        low=6,
        middle=10,
        high=12,
        basis="judgment",
        reasoning="Bean prices can hurt more than they can help, so the range leans down.",
        why_no_source="The report doesn't say what moves the margin.",
        driven_by={"economy": 0.6},
        **AUTHOR,
    ),
    Assumption(
        metric="profit_kept",
        period=NOW,
        unit="percent",
        fixed_value=50,
        basis="method_default",
        reasoning="The owners take the other half. That is their rule for every project.",
        sources=[RULES],
        **AUTHOR,
    ),
    Fact(
        metric="savings",
        period=NOW,
        unit="USD million",
        value=4,
        verified=True,
        basis="sourced",
        reasoning="Money in the bank, on the report's first page.",
        sources=[REPORT],
        **AUTHOR,
    ),
    Fact(
        metric="roastery_cost",
        period=NOW,
        unit="USD million",
        value=21,
        verified=True,
        basis="sourced",
        reasoning="The builder's fixed price, machines included.",
        sources=[Source(url="https://example.com/quote", published_on=TODAY)],
        **AUTHOR,
    ),
    forecast(
        "shops",
        TIMELINE.span(1, 3),
        "shops",
        "shops[t-1] * (1 + shop_growth[t])",
        "Last year's shops plus growth.",
        observable=True,
    ),
    forecast(
        "sales",
        TIMELINE.span(1, 3),
        "USD",
        "shops[t] * sales_per_shop",
        "Shops times sales per shop.",
        observable=True,
    ),
    forecast(
        "profit",
        TIMELINE.span(1, 3),
        "USD",
        "sales[t] * margin",
        "The share of sales that is left.",
        observable=True,
    ),
    forecast(
        "own_money",
        NOW,
        "USD million",
        "savings + sum(profit[1..3]) * profit_kept",
        "What is in the bank, plus the profit kept from 2030 to 2032.",
    ),
    forecast(
        "average_money",
        NOW,
        "USD million",
        "across_cases(own_money)",
        "Each case counts for its weight.",
    ),
    forecast(
        "money_left",
        NOW,
        "USD million",
        "average_money - roastery_cost",
        "What the chain has, less what the roastery costs.",
    ),
    forecast(
        "is_enough",
        NOW,
        "yes/no",
        "if(own_money >= roastery_cost, 1, 0)",
        "Over all draws, this is the chance that the chain needs no loan.",
    ),
]

GRAPH = Graph(
    title="Coffee Chain: a roastery without a loan? (made-up example)",
    as_of=TODAY,
    timeline=TIMELINE,
    metrics=METRICS,
    claims=CLAIMS,
    causes=[
        Cause(id="economy", name="The economy", definition="How much people spend on small treats.")
    ],
    events=[
        Event(
            id="rival_enters",
            name="A rival opens nearby",
            question="Does a national chain open in the home city by the end of 2030?",
            probability=0.4,
            resolves_on=date(2030, 12, 31),
            basis="judgment",
            reasoning="It has opened in two of five comparable cities.",
            why_no_source="A count from the example.",
            set_by=Person(name="Example owner"),
            set_on=TODAY,
        )
    ],
    cases=[
        Case(
            id="no_rival",
            name="Business as usual",
            weight=WeightByAnswer(event="rival_enters", if_yes=0.2, if_no=0.9),
            basis="judgment",
            reasoning="Sales per shop stay where they are.",
            sources=[REPORT],
            **AUTHOR,
        ),
        Case(
            id="price_war",
            name="Price war",
            weight=WeightByAnswer(event="rival_enters", if_yes=0.8, if_no=0.1),
            changes=[
                Change(metric="margin", middle=7, reasoning="Prices fall by about 3% of sales.")
            ],
            basis="judgment",
            reasoning="A rival nearby forces lower prices.",
            sources=[REPORT],
            **AUTHOR,
        ),
    ],
    decision=Decision(
        metric="money_left",
        above=0,
        meaning="Above zero, the chain can pay for the roastery with its own money by 2032.",
        answer_if_above="No loan needed",
        answer_if_not_above="The chain needs a loan",
    ),
    view=View(
        blocks=[
            Block(id="growth", label="Growth", metrics=["shop_growth", "shops"]),
            Block(id="economics", label="What a shop earns", metrics=["sales_per_shop", "margin"]),
            Block(id="results", label="Sales and profit", metrics=["sales", "profit"]),
            Block(
                id="money",
                label="The chain's own money",
                metrics=["savings", "profit_kept", "own_money"],
            ),
            Block(
                id="answer",
                label="Is it enough for the roastery?",
                metrics=["roastery_cost", "average_money", "is_enough", "money_left"],
                open=True,
            ),
        ],
        cases_show="own_money",
    ),
)

if __name__ == "__main__":
    path = Path(__file__).with_suffix(".json")
    path.write_text(json.dumps(GRAPH.to_json(), indent=2) + "\n", encoding="utf-8")
    print(path)
