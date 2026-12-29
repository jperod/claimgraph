# Building a model with Claimgraph, for AI agents

You write one JSON file: the graph. Claimgraph checks it, calculates it and shows what the answer depends on. It never
judges your evidence, so that part is your job.

## The rules

1. Write down the question and the drivers before you search for numbers.
2. Split each driver until its parts can be checked against something real. Stop when another split no longer changes the
   answer.
3. Never invent a source. Without one, set `basis` to `judgment` and say in `why_no_source` why there is none.
4. Write down your ranges before you calculate the answer.
5. Never change a number because you don't like the answer. Change it when you find new evidence, and say which.
6. Set `verified` to `true` only when you opened the original source yourself.
7. Say which assumptions could change the answer. "I can't tell" is a good answer.
8. Let another agent, which hasn't seen your reasoning, attack the result.

## The order of work

Run the commands from the folder of the project, with `uv run` in front: `uv run claimgraph check model.json`.

1. **Question.** One number, and the line that it has to stay above. That is the `decision`.
2. **Drivers.** What causes that number? Write the formulas first, without any values.
3. **Evidence.** Look for a source for each driver. Write down a low, a middle and a high.
4. **Check.** `claimgraph check model.json` lists the problems, each with its fix. It reads the form of the file first, and
   the units and formulas only when that is right, so a second round is normal.
5. **Calculate.** `claimgraph calculate model.json` prints the answer with its range, and what it becomes when one
   assumption is wrong.
   It uses 10,000 random draws, which is enough to work with. `--draws 100000` makes the ends of the range steadier. More
   draws never repair a weak assumption.
6. **Attack.** Start with the lines that say `changes the answer`. If there are none, take the lines at the top, which move
   it most, and ask what happens when two of them are wrong together. Then ask what the model leaves out.
7. **Show.** `claimgraph draw model.json --output result` writes `result.html`, a page that a person can open and change,
   with `result.png` and `result.json`. Don't use the name of your model, because that file is a `.json` too. `publish`
   does the same, but its files can't be replaced later.

## How deep to go

| Model   | Example                                               | Good enough?                              |
| ------- | ----------------------------------------------------- | ----------------------------------------- |
| Shallow | Sales = last year × 1.10                              | No. Nothing says where the 10% comes from |
| Deep    | Sales = customers per day × spend per customer × days | Yes. Somebody can count each part         |

Claimgraph accepts both. It can't see that the first one stops too early.

## A complete example

Does a new café earn its rent back? All numbers are made up. The same file is in
[`examples/cafe.json`](../examples/cafe.json).

```json
{
  "title": "A new café (made-up example)",
  "as_of": "2030-01-15",
  "metrics": [
    {
      "id": "customers",
      "name": "Customers per day",
      "unit": "customers per day",
      "scope": "cafe",
      "definition": "Paying customers on an open day."
    },
    {
      "id": "spend",
      "name": "Spend per customer",
      "unit": "USD per customer",
      "scope": "cafe",
      "definition": "Average bill, without tax."
    },
    {
      "id": "open_days",
      "name": "Open days",
      "unit": "days",
      "scope": "cafe",
      "definition": "Days open in a year."
    },
    {
      "id": "running_costs",
      "name": "Running costs",
      "unit": "percent",
      "scope": "cafe",
      "scale": "share",
      "definition": "Beans, staff and power, as a share of sales."
    },
    {
      "id": "rent",
      "name": "Rent",
      "unit": "USD",
      "scope": "cafe",
      "definition": "Rent for a year."
    },
    {
      "id": "sales",
      "name": "Sales",
      "unit": "USD",
      "scope": "cafe",
      "definition": "Sales in a year."
    },
    {
      "id": "left_over",
      "name": "Left after rent",
      "unit": "USD",
      "scope": "cafe",
      "definition": "What the owner keeps in a year."
    }
  ],
  "claims": [
    {
      "kind": "assumption",
      "metric": "customers",
      "period": { "end": "2030-01-15" },
      "unit": "customers per day",
      "low": 90,
      "middle": 130,
      "high": 160,
      "basis": "sourced",
      "reasoning": "Three cafés in the same street had 95, 128 and 150 on the days that were counted.",
      "sources": [
        {
          "document": "Own count of three cafés, November 2029 (made up)",
          "published_on": "2029-11-30"
        }
      ],
      "set_by": { "kind": "agent", "name": "example-agent" },
      "set_on": "2030-01-15"
    },
    {
      "kind": "assumption",
      "metric": "spend",
      "period": { "end": "2030-01-15" },
      "unit": "USD per customer",
      "low": 5.5,
      "middle": 6.5,
      "high": 7.2,
      "basis": "judgment",
      "reasoning": "A coffee costs 4 dollars, and about half of the customers also buy food.",
      "why_no_source": "The cafés nearby don't publish their average bill.",
      "set_by": { "kind": "agent", "name": "example-agent" },
      "set_on": "2030-01-15"
    },
    {
      "kind": "assumption",
      "metric": "open_days",
      "period": { "end": "2030-01-15" },
      "unit": "days",
      "fixed_value": 310,
      "basis": "judgment",
      "reasoning": "Closed on Sundays and three holidays. The owner decides this.",
      "why_no_source": "It is a choice, not a forecast.",
      "set_by": { "kind": "person", "name": "Example owner" },
      "set_on": "2030-01-15"
    },
    {
      "kind": "assumption",
      "metric": "running_costs",
      "period": { "end": "2030-01-15" },
      "unit": "percent",
      "low": 72,
      "middle": 78,
      "high": 86,
      "basis": "sourced",
      "reasoning": "Half of small cafés spend 74 to 83% of their sales on this.",
      "sources": [
        {
          "document": "Trade survey 2029, table 4 (made up)",
          "published_on": "2029-06-01"
        }
      ],
      "set_by": { "kind": "agent", "name": "example-agent" },
      "set_on": "2030-01-15"
    },
    {
      "kind": "fact",
      "metric": "rent",
      "period": { "end": "2030-01-15" },
      "unit": "USD",
      "value": 48000,
      "verified": true,
      "basis": "sourced",
      "reasoning": "The yearly rent in the draft contract.",
      "sources": [
        {
          "document": "Draft rental contract, page 2 (made up)",
          "published_on": "2030-01-10"
        }
      ],
      "set_by": { "kind": "agent", "name": "example-agent" },
      "set_on": "2030-01-15"
    },
    {
      "kind": "forecast",
      "metric": "sales",
      "period": { "end": "2030-01-15" },
      "unit": "USD",
      "formula": "customers * spend * open_days",
      "observable": true,
      "basis": "judgment",
      "reasoning": "Every customer pays once per visit.",
      "why_no_source": "It follows from what the words mean.",
      "set_by": { "kind": "agent", "name": "example-agent" },
      "set_on": "2030-01-15"
    },
    {
      "kind": "forecast",
      "metric": "left_over",
      "period": { "end": "2030-01-15" },
      "unit": "USD",
      "formula": "sales * (1 - running_costs) - rent",
      "observable": true,
      "basis": "judgment",
      "reasoning": "What is left of the sales after running costs and rent.",
      "why_no_source": "It follows from what the words mean.",
      "set_by": { "kind": "agent", "name": "example-agent" },
      "set_on": "2030-01-15"
    }
  ],
  "decision": {
    "metric": "left_over",
    "above": 0,
    "meaning": "Above 0, the café earns its rent back.",
    "answer_if_above": "The café earns its rent",
    "answer_if_not_above": "The café loses money"
  }
}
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

So an honest answer is: "It can go either way. In the middle it earns $9,629, but higher running costs or too few customers
turn that into a loss. Check those two first."

## What the entries mean

Every metric has:

- **`unit`**: see [Units](#units). An entry has to repeat the unit of its metric, which catches 0.40 typed for 40 percent.
- **`scope`**: what it is about, such as `cafe`. Use `world` for what is true for everybody.
- **`scale`**: `positive` for a number that can't go below 0, `share` for one between 0 and 100%. Leave it out otherwise. A
  forecast is held to it with every assumption at its middle, but not in every random draw.

Every entry has:

- **`kind`**
  - `fact`: something observed. It needs a `value`, a source, and `verified`.
  - `assumption`: something taken as given. Usually `low`, `middle` and `high`: one outcome in ten falls below low, half
    below middle, and one in ten above high. Use `fixed_value` for a choice that doesn't vary, and `probability` for yes
    or no.
  - `forecast`: something calculated. It has a `formula` and never a typed value. `observable` says whether reality will
    show the number one day.
  - `actual`: a fact that replaces a forecast when its period has ended.
- **`period`**: the day or the time it is about. `{ "end": "2030-01-15" }` is one day. Add a `start` for a longer time. If
  time plays no role, use the date of the question everywhere.
- **`basis`**: what stands behind it. `sourced`, `judgment`, `method_default` for a rule of your method, or
  `reconstructed` for a number that was worked back from a known answer. Be honest about the last one.
- **`sources`**: a `document`, a `url`, or both, and `published_on`. If a source gives only a month or a year, use its last
  day. If it has no date at all, leave `published_on` out. Only a fact has `verified`, so for an assumption say in the
  `reasoning` whether you opened the source yourself.

The graph has an `as_of`, the date of the question. A fact or source from after that date is refused, because nobody could
know it.

## Shared causes and cases

When two things tend to go wrong together, give them a shared cause. Without one, the range of the answer is too narrow.
Define the cause once, and say in each assumption how strongly it moves with it, from -1 to 1:

```json
{ "driven_by": { "street": 0.6 } }
```

A case is a different story, with a weight. It changes one or more assumptions. A bad outcome is no case; it is the low end
of a range. These parts stand beside `metrics` and `claims`:

```json
{
  "causes": [
    {
      "id": "street",
      "name": "How busy the street is",
      "definition": "On a busy street more people come in, and each spends a little more."
    }
  ],
  "cases": [
    {
      "id": "as_usual",
      "name": "No rival",
      "weight": 0.75,
      "basis": "judgment",
      "reasoning": "No shop in the street is for rent today.",
      "why_no_source": "Nobody publishes who plans to open.",
      "set_by": { "kind": "agent", "name": "example-agent" },
      "set_on": "2030-01-15"
    },
    {
      "id": "rival",
      "name": "A rival opens",
      "weight": 0.25,
      "changes": [
        {
          "metric": "customers",
          "middle": 100,
          "reasoning": "Some customers try the new place and stay there."
        }
      ],
      "basis": "judgment",
      "reasoning": "One new café opened in this street in the last four years.",
      "why_no_source": "Own count. Nobody publishes it.",
      "set_by": { "kind": "agent", "name": "example-agent" },
      "set_on": "2030-01-15"
    }
  ]
}
```

The weights add up to 1. The answer shows the first case. For the average over all cases, add a forecast with the formula
`across_cases(left_over)` and make that the `decision`. This average is one number without a range. So add a yes/no forecast
too, such as `if(left_over > 0, 1, 0)`: over all draws, the page shows the chance of "yes".

## Units

Units count along. `USD per customer` times `customers per day` times `days` gives `USD`. Adding dollars to customers is
refused.

- Money and size: `USD`, `EUR million`, `USD per customer`. `thousand`, `million` and `billion` are understood.
- Things: count them in their own word, such as `shops`, `rooms` or `hours per room`. One room and two `rooms` are the same
  unit.
- Powers: `m^2` or `m²`
- Several at once: write them after each other, such as `volunteer hours per room`
- Percentages: `percent`. In a formula, 78 percent is 0.78, so write `1 - running_costs`.
- A plain number: `ratio`. Years are plain numbers too.
- Yes or no: `yes/no`

To turn one unit into another, multiply by a fixed assumption. One millimetre of rain on one square metre is one litre, so
`roof * rain * litres_per_mm` needs `litres_per_mm` with the value 1 and the unit `litres per m^2 mm`.

## Formulas

- `+ - * / ^`, brackets, and `< <= > >=`, which give 1 or 0
- `min`, `max`, `clip(x, low, high)`, `if(condition, yes, no)`, `exp`, `ln`, `sqrt`
- The condition of an `if` is a comparison, such as `level > 0`, or a yes/no number
- Periods: `shops[t-1] * (1 + growth[t])`, `profit[3]`, `sum(cash[1..10])`. See [Years and weeks](#years-and-weeks)
- `across_cases(value)`: the average over all cases, each by its weight
- `goal_seek(change, target, equals, low, high)`: the value of `change` at which `target` equals `equals`
- `normal_cdf(x)`: the share of a standard normal curve below `x`, such as 0.5 for 0 and 0.9 for 1.2816

## Years and weeks

When a number changes over time, give the graph a `timeline`. It lists the periods in order, and `first_index` is the number of
the first one. Period 0 is often "now", the last thing that is known:

```json
{
  "timeline": {
    "first_index": 0,
    "periods": [
      { "start": "2030-05-25", "end": "2030-05-31" },
      { "start": "2030-06-01", "end": "2030-06-07" },
      { "start": "2030-06-08", "end": "2030-06-14" }
    ]
  }
}
```

- A forecast gets a list of these periods, each written exactly as in the timeline. Its formula is calculated once for each.
  In it, `t` is the period itself and `t-1` the one before: `level[t-1] + collected[t] - needed`.
- The start is a fact for period 0. Without it, `level[t-1]` has nothing to begin with.
- A range covers one period. For three weeks of rain, write three assumptions, each with its own `id` and period. A
  `fixed_value` can be a list, with one number for each period.
- A number outside the timeline, such as the size of a tank, has the date of the question as its period. Use it without
  brackets.
- `[1..10]` works only in `sum`. For the lowest of three, write `min(level[1], level[2], level[3])`.

[The rain tank](../examples/rain_tank.json) is a complete example.

## When something is refused

Each problem has the name of the rule, the entry, what is wrong and how to fix it:

```text
[missing_source] spend: it is a judgment without a source. Add a source, or fill in 'why_no_source'.
```

Fix the reason, not the message. "None found" is a poor `why_no_source`. Say where you looked.

## Before you hand it over

Tell the person, in plain words:

1. The answer, with its range.
2. The two or three assumptions that could change it.
3. Which numbers are judgments, and which sources nobody has checked.
4. What you would look up next.
