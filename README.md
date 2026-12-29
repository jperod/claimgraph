# Claimgraph

Build models from first principles, where every number has a reason.

Most models end as one number, and nobody remembers which parts were facts and which were guesses. Claimgraph keeps the
whole chain. It refuses numbers without a reason, carries the uncertainty through to the answer, and shows what would
have to be wrong for the answer to change.

![Can a made-up coffee chain build its own roastery without a loan? From the facts to the answer](https://raw.githubusercontent.com/jperod/claimgraph/main/examples/coffee_chain.png)

This is the start of a page that works offline.
[Download the page](https://github.com/jperod/claimgraph/blob/main/examples/coffee_chain.html), open it, click a block
and change a number.

> **This is an early preview.** The calculations are tested, but the file format can still change. See
> [Status](#status).

## Try it

You need Python 3.12 or newer, on Linux, macOS or Windows:

```bash
pip install claimgraph
```

In a project with [uv](https://docs.astral.sh/uv/), use `uv add claimgraph` instead. Then download
[cafe.json](https://github.com/jperod/claimgraph/blob/main/examples/cafe.json), which asks if a new café earns its rent
back. The numbers are made up:

```bash
claimgraph calculate cafe.json
```

It prints:

```text
The café earns its rent. Left after rent: $9,629
80% range: -$17,984 to $31,249, expected value $5,942

If only one of these is wrong (low to high):
  Running costs: $25,346 to -$11,327  changes the answer
  Customers per day: -$8,103 to $22,928  changes the answer
  Spend per customer: $763.00 to $15,835
```

With every number at its middle, the café earns its rent. But the range says that it can also lose money, and either
higher running costs or too few customers is enough for that. Those are the two numbers to check first.

```bash
claimgraph draw cafe.json --output result
```

This writes a picture, a JSON record, and a page that works offline. Open the page, click a block, change a number, and
the answer recalculates.

## For people and for agents

People choose the question, judge the evidence and make the decision. AI agents do the legwork: they search sources,
fill in entries and attack the result. Both work on the same file, and the calculation is ordinary code, so neither can
change how it is done. The same graph and seed always give the same numbers.

- **People:** start with [Try it](#try-it).
- **Agents:** read [the guide for agents](https://github.com/jperod/claimgraph/blob/main/docs/for-agents.md). It has the
  rules, the order of work and a complete example.

## What to use it for

It fits questions that end in one number, where you have to guess some of the parts:

- **Is it worth it?** A new café, solar panels on the roof, a machine that saves work.
- **Will it be enough?** Savings, water, seats, hours, staff.
- **What will it cost?** A renovation, a move, an event with 200 guests.
- **Whose number is right?** Two people disagree. Put both beliefs in one graph, and see which difference matters.
- **Checking an agent.** An AI hands you a conclusion. Ask for the graph too, so that you can see which parts are facts.

It is the wrong tool when:

- a simple sum is enough, because nothing in it is uncertain
- you have a lot of data and want to find a pattern in it. Use statistics or machine learning
- you want a quick estimate with a few ranges, without reasons and sources.
  [Guesstimate](https://www.getguesstimate.com/) and [Squiggle](https://www.squiggle-language.com/) are lighter
- the answer isn't a number, or nobody can say what it depends on

## First principles

Split a number until each part can be checked against something real. Stop when another split no longer changes the
answer.

| Model   | Example                                    | First principles?                         |
| ------- | ------------------------------------------ | ----------------------------------------- |
| Shallow | Sales = last year × 1.10                   | No, the 10% is a guess                    |
| Deep    | Sales = shops × customers per shop × price | Yes, each part is real and can be checked |

Claimgraph supports the deep model, but it can't force it. It accepts both.

## Against fooling yourself

| How people fool themselves                  | What helps                                       | Works today   |
| ------------------------------------------- | ------------------------------------------------ | ------------- |
| They hide a guess among the facts           | Facts, assumptions and forecasts are separate    | Yes           |
| They type in the answer that they want      | A forecast needs a formula, never a typed number | Yes           |
| They sound too certain                      | Ranges carry through to the answer               | Yes           |
| They argue about details                    | It shows which assumptions can change the answer | Yes           |
| They choose numbers that fit the answer     | Fitted numbers are marked and counted            | Only the mark |
| They change numbers after seeing the answer | Numbers are locked before the calculation        | Not yet       |
| They never look back at old forecasts       | Forecasts get a score when the result is known   | Not yet       |

## What it can't do

- It checks that a reason exists, not that it is a good one.
- It sees that a source is named, but doesn't open it. Somebody else has to check the sources that matter most.
- It doesn't know whether your model is deep enough, or whether a formula makes sense.
- A neat graph is no proof. A wrong assumption gives a wrong answer, calculated perfectly.
- It gives no advice, and all examples are made up.

## The building blocks

| Object       | What it holds                                               | Example                               |
| ------------ | ----------------------------------------------------------- | ------------------------------------- |
| `Metric`     | What is measured, and its unit                              | Profit margin, in percent             |
| `Fact`       | Something observed                                          | The rent is $48,000 a year            |
| `Assumption` | Something taken as given, usually as a range                | The margin will be 6 to 12%           |
| `Forecast`   | Something calculated. It has a formula, never a typed value | Profit = sales × margin               |
| `Actual`     | A fact that replaces a forecast once its period has ended   | 2030 sales were $90m                  |
| `Case`       | A story with a weight, and the assumptions it changes       | Price war, 38%, margin around 7%      |
| `Event`      | A dated yes/no question. The answer can shift the weights   | Does a rival open by the end of 2030? |
| `Cause`      | Something that moves several assumptions together           | The economy                           |
| `Settlement` | The choice between two beliefs that contradict each other   | Use the cautious margin, and why      |

A metric is separate from what we claim about it, because the same number is a forecast today and a fact next year.

## How a range becomes an expected value

An assumption is entered as three numbers. **Together they are the probability curve**, so nothing else is needed:

| Margin below 6% (low) | 6% to 10% (middle) | 10% to 12% (high) | Above 12% |
| --------------------- | ------------------ | ----------------- | --------- |
| 10% of outcomes       | 40%                | 40%               | 10%       |

- **The expected value is the average of that curve.** For 6 / 10 / 12 it is 9.4%, below the middle of 10%, because the
  range leans down. To estimate it by hand, take 30% of low, 40% of middle and 30% of high.
- **Forecasts get their curve from their inputs.** The library draws every assumption 10,000 times, calculates each
  formula for every draw, and reports the range and the average of the results.
- **More assumptions don't simply multiply the uncertainty.** Independent errors partly cancel. Errors with a shared
  cause add up, which is what `driven_by` is for: in a recession, sales and margins fall together.
- **Use a `Case` for a different story, not for a bad outcome.** "The margin disappoints" is the low end of a range. "A
  rival starts a price war" is a case, with its own weight.
- **Two averages can differ.** `across_cases(...)` weighs each case with its assumptions at their middle. The average
  over all draws also counts how far each range leans. The page shows both.

Other inputs are possible when they fit better: a `probability`, a named `curve` (normal, log-normal or beta), or a
`fixed_value` for choices that don't vary.

## In code

```python
from datetime import date

from claimgraph import (
    Agent,
    Assumption,
    Decision,
    Fact,
    Forecast,
    Graph,
    Metric,
    Period,
    Record,
    Source,
)

today = Period(end=date(2030, 1, 15))
author = {"set_by": Agent(name="example-agent"), "set_on": today.end}
report = Source(document="Annual report 2029, page 4", published_on=date(2030, 1, 10))


def metric(name: str, unit: str, definition: str) -> Metric:
    return Metric(id=name.lower(), name=name, unit=unit, definition=definition, scope="example")


graph = Graph(
    title="Profit next year",
    as_of=today.end,
    metrics=[
        metric("Sales", "USD million", "Sales in a year."),
        metric("Margin", "percent", "Profit as a share of sales."),
        metric("Profit", "USD million", "What is left of sales."),
    ],
    claims=[
        Fact(
            metric="sales",
            period=today,
            unit="USD million",
            value=120,
            verified=True,
            basis="sourced",
            reasoning="Sales as reported.",
            sources=[report],
            **author,
        ),
        Assumption(
            metric="margin",
            period=today,
            unit="percent",
            low=6,
            middle=10,
            high=12,
            basis="judgment",
            reasoning="Bean prices can hurt more than they can help.",
            why_no_source="The report doesn't say what moves the margin.",
            **author,
        ),
        Forecast(
            metric="profit",
            period=today,
            unit="USD million",
            formula="sales * margin",
            observable=True,
            basis="judgment",
            reasoning="The share of sales that is left.",
            sources=[report],
            **author,
        ),
    ],
    decision=Decision(
        metric="profit",
        above=10,
        meaning="Above 10, the loan can be repaid.",
        answer_if_above="The loan is safe",
        answer_if_not_above="The loan is at risk",
    ),
)

results = graph.calculate()
results.value("profit")  # 12.0, with the margin at its middle
results.spread("profit").average  # 11.3, the expected value
Record.of(graph).save("profit")  # profit.json, profit.html and profit.png
```

## More examples

All of them are made up:

- **[The café](https://github.com/jperod/claimgraph/blob/main/examples/cafe.json):** does it earn its rent? The smallest
  one.
- **[The rain tank](https://github.com/jperod/claimgraph/blob/main/examples/rain_tank.json):** does it water the school
  garden all summer? It counts in weeks, and has nothing to do with money.
- **[The coffee chain](https://github.com/jperod/claimgraph/blob/main/examples/coffee_chain.py):** can it build its own
  roastery without a loan? With years, cases, an event and a layout. Its
  [finished page](https://github.com/jperod/claimgraph/blob/main/examples/coffee_chain.html) is there too: download it
  and open it in your browser.

## What it refuses

A graph with any of these problems gives no result, because a number with a hole beneath it looks as solid as one
without. Every message names the object, the problem and the fix, so an agent can correct itself.

- **Weak entries:** no reasoning, no source and no explanation why, or a fact or source from after the date of the
  question.
- **Numbers that can't be right:** a range out of order, a percentage outside the limits of its metric, a forecast typed
  in by hand.
- **Broken logic:** a missing input, a loop, dollars added to shops, a division by zero, case weights that don't add up
  to 100%.
- **Contradictions:** two beliefs about the same number, or two metrics whose names have the same words.

These checks prove that a reason exists, not that it is a good one. That is why the page starts with the assumptions
that could change the answer on their own. For each one it says where the answer changes, and how likely that is.

## How it is built

Python checks the form of every entry. The core checks the logic, calculates and draws. It is written in Rust, and is
small enough to go into every saved page as WebAssembly. Python and the page run the same code, so a number recalculated
in the page can't differ from the saved one.
[Performance](https://github.com/jperod/claimgraph/blob/main/docs/performance.md) has the measurements.

| Folder                              | Contents                                                                                              |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `crates/core/`                      | Checks, formulas, random draws, layout and drawing                                                    |
| `crates/python/`, `crates/browser/` | Thin bindings around the core                                                                         |
| `python/claimgraph/`                | Pydantic models, templates, saved records, command line                                               |
| `examples/`, `tests/`               | Made-up models, and tests against calculations by hand                                                |
| `benchmarks/`                       | The measurements in [Performance](https://github.com/jperod/claimgraph/blob/main/docs/performance.md) |

To run it from the source, you need [git](https://git-scm.com/), a recent uv and [Rust](https://rustup.rs/). The first
run compiles the core, which takes a minute or two:

```bash
git clone https://github.com/jperod/claimgraph
cd claimgraph
uv run claimgraph calculate examples/cafe.json
cargo test -p claimgraph-core
uv run pytest        # the page tests need Google Chrome
uv run ruff check
```

## Status

Version 0.1, an early preview:

- **Tested:** every change runs all tests on Linux, macOS and Windows, including the page in Chrome.
- **Ready-made packages:** for Linux and macOS (Intel, AMD and ARM) and for Windows (Intel and AMD). On other systems,
  `pip` compiles the source, which needs Rust.
- **Can still change:** the file format and the names in Python.
  [CHANGELOG.md](https://github.com/jperod/claimgraph/blob/main/CHANGELOG.md) has what changed, and
  [ROADMAP.md](https://github.com/jperod/claimgraph/blob/main/ROADMAP.md) what comes next.

## Contributing

Help is welcome, also without writing code:

- **Try it on a question of your own**, and tell us where you got stuck. This helps most right now.
- **Send a model that it handles badly.** Open an issue with the smallest graph that shows it, with made-up numbers.
- **Pick something from the [roadmap](https://github.com/jperod/claimgraph/blob/main/ROADMAP.md).** Open an issue first,
  so that nobody does the work twice.

[CONTRIBUTING.md](https://github.com/jperod/claimgraph/blob/main/CONTRIBUTING.md) has the details, and
[AGENTS.md](https://github.com/jperod/claimgraph/blob/main/AGENTS.md) the commands and the rules for a change.

## License

[MIT](https://github.com/jperod/claimgraph/blob/main/LICENSE). The bundled Inter font has its own
[Open Font License](https://github.com/jperod/claimgraph/blob/main/crates/python/fonts/OFL.txt), and the Rust libraries
inside have [theirs](https://github.com/jperod/claimgraph/blob/main/crates/python/THIRD-PARTY-LICENSES.txt), which are
as free as MIT.
