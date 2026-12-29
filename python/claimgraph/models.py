"""The objects a graph is made of.

A `Metric` says what is measured. A claim (`Fact`, `Actual`, `Assumption` or `Forecast`) says what
we hold about it for one period. The two are separate because the same metric is a forecast this
year and a fact next year.
"""

import json
from collections.abc import Iterator
from datetime import date, timedelta
from enum import StrEnum
from itertools import pairwise
from pathlib import Path
from typing import Annotated, Any, Literal, Self

from pydantic import (
    BaseModel,
    ConfigDict,
    Field,
    HttpUrl,
    ValidationError,
    model_validator,
)

from claimgraph import engine
from claimgraph.errors import ClaimgraphError, Problem, problems_in, rejection
from claimgraph.results import Results

Id = Annotated[str, Field(pattern=r"^[a-z][a-z0-9_]*$")]
Text = Annotated[str, Field(min_length=1, pattern=r"\S")]
Number = Annotated[float, Field(allow_inf_nan=False)]
Chance = Annotated[float, Field(ge=0, le=1)]
Answer = Annotated[str, Field(min_length=1, max_length=40, pattern=r"\S")]


class Model(BaseModel):
    """Refuses unknown fields, so a misspelt one can't be lost silently."""

    model_config = ConfigDict(extra="forbid", frozen=True)


class Period(Model):
    """A stretch of time, or a single day when `start` is left out."""

    start: date | None = None
    end: date

    @model_validator(mode="after")
    def _runs_forwards(self) -> Self:
        if self.start and self.start > self.end:
            raise rejection("invalid_field", "the period ends before it starts", "Swap the dates.")
        return self


class Timeline(Model):
    """Consecutive periods that formulas step through with `[t]` and `[t-1]`."""

    first_index: int
    """The position of the first period. With -4, the fifth period is 0."""
    periods: Annotated[list[Period], Field(min_length=1)]

    @model_validator(mode="after")
    def _is_consecutive(self) -> Self:
        for earlier, later in pairwise(self.periods):
            if later.start is None or later.start - earlier.end != timedelta(days=1):
                problem = f"the period after {earlier.end} doesn't start the next day"
                raise rejection(
                    "invalid_field", problem, "List the periods in order, without gaps."
                )
        return self

    def period(self, index: int) -> Period:
        place = index - self.first_index
        if not 0 <= place < len(self.periods):
            raise IndexError(f"the timeline has no period {index}")
        return self.periods[place]

    def span(self, first: int, last: int) -> list[Period]:
        return [self.period(index) for index in range(first, last + 1)]


class Metric(Model):
    """What is measured, whether or not anyone knows its value yet."""

    id: Id
    name: Text
    definition: Text
    unit: Text
    scope: Text
    """`world` for beliefs that every subject shares, otherwise the subject, such as one shop."""
    scale: Literal["plain", "positive", "share"] = "plain"
    """`positive` never goes below 0 and `share` stays between 0% and 100%."""
    lowest: Number | None = None
    highest: Number | None = None
    aliases: list[Text] = []
    distinct_from: dict[Id, Text] = {}
    """Metrics that sound the same, each with how this one differs."""
    topic: Annotated[str, Field(pattern="")] = ""
    """A pattern, even an empty one, also refuses broken characters."""


class Source(Model):
    """Where a number or a reason comes from: a link, or a document on file."""

    url: HttpUrl | None = None
    document: Text | None = None
    """The name of a document, and where in it to look."""
    published_on: date | None = None

    @model_validator(mode="after")
    def _points_somewhere(self) -> Self:
        if not (self.url or self.document):
            problem = "the source has no url and no document"
            raise rejection("missing_source", problem, "Fill in one of them.")
        return self


class Person(Model):
    kind: Literal["person"] = "person"
    name: Text


class Agent(Model):
    kind: Literal["agent"] = "agent"
    name: Text


Author = Annotated[Person | Agent, Field(discriminator="kind")]


class Basis(StrEnum):
    """How much stands behind an entry."""

    SOURCED = "sourced"
    JUDGMENT = "judgment"
    METHOD_DEFAULT = "method_default"
    """A rule of the method, not evidence about this subject."""
    RECONSTRUCTED = "reconstructed"
    """Worked back from a known answer."""


class Evidence(Model):
    """What every entry must carry: why it is so, where that comes from, who says it and when."""

    basis: Basis
    reasoning: Text
    sources: list[Source] = []
    why_no_source: Text | None = None
    set_by: Author
    set_on: date

    @model_validator(mode="after")
    def _has_a_source(self) -> Self:
        if self.sources:
            return self
        if self.basis != Basis.JUDGMENT:
            problem = f"it is '{self.basis}' but has no source"
            raise rejection("missing_source", problem, "Add a source, or call it a judgment.")
        if not self.why_no_source:
            problem = "it is a judgment without a source"
            raise rejection("missing_source", problem, "Add a source, or fill in 'why_no_source'.")
        return self


class Claim(Evidence):
    id: Id | None = None
    """Only needed when two claims cover the same metric. Defaults to the metric's id."""
    metric: Id
    period: Period | Annotated[list[Period], Field(min_length=1)]
    unit: Text
    """Must equal the metric's unit. It catches 0.40 entered where 40 percent was meant."""

    @property
    def periods(self) -> list[Period]:
        return self.period if isinstance(self.period, list) else [self.period]

    def _require_one_value_per_period(self, values: Any) -> None:
        given = len(values) if isinstance(values, list) else 1
        if given != len(self.periods):
            problem = f"it has {len(self.periods)} periods but {given} values"
            raise rejection("missing_field", problem, "Give one value per period.")


def _require_rising(low: float, middle: float, high: float) -> None:
    if not low < middle < high:
        problem = f"low {low:g}, middle {middle:g} and high {high:g} don't rise"
        fix = "Order them. Use 'fixed_value' for a number that doesn't vary."
        raise rejection("range_out_of_order", problem, fix)


class Fact(Claim):
    """Something observed. A fact that was measured imprecisely can carry a low and a high."""

    kind: Literal["fact"] = "fact"
    value: Number | list[Number]
    low: Number | None = None
    high: Number | None = None
    verified: bool
    """True when checked against the original source, not copied from a summary."""

    @model_validator(mode="after")
    def _is_complete(self) -> Self:
        if not self.sources:
            fix = "Add its source, or make it an Assumption."
            raise rejection("missing_source", "a fact needs a source", fix)
        self._require_one_value_per_period(self.value)
        if (self.low is None) != (self.high is None):
            raise rejection("missing_field", "it has only one of low and high", "Fill in both.")
        if self.low is not None and self.high is not None:
            if isinstance(self.value, list):
                problem = "a range covers a single period"
                raise rejection("invalid_field", problem, "Write one fact per period.")
            _require_rising(self.low, self.value, self.high)
        return self


class Actual(Fact):
    """A fact that replaces a forecast, because its period has ended."""

    kind: Literal["actual"] = "actual"  # type: ignore[assignment]


class Normal(Model):
    kind: Literal["normal"] = "normal"
    mean: Number
    standard_deviation: Annotated[Number, Field(gt=0)]


class LogNormal(Model):
    kind: Literal["log_normal"] = "log_normal"
    median: Annotated[Number, Field(gt=0)]
    log_standard_deviation: Annotated[Number, Field(gt=0)]


class Beta(Model):
    kind: Literal["beta"] = "beta"
    alpha: Annotated[Number, Field(gt=0)]
    beta: Annotated[Number, Field(gt=0)]


class Assumption(Claim):
    """Something taken as given: a range, a chance, a named curve or a fixed value.

    A range is a full probability curve, so it needs no separate probabilities. Outcomes land below
    low 10% of the time, below middle 50% and above high 10%.
    """

    kind: Literal["assumption"] = "assumption"
    low: Number | None = None
    """The 10th percentile: one outcome in ten should land below it."""
    middle: Number | None = None
    """The median: as likely to be too high as too low. A lopsided range has another average."""
    high: Number | None = None
    """The 90th percentile: one outcome in ten should land above it."""
    probability: Chance | None = None
    curve: Annotated[Normal | LogNormal | Beta, Field(discriminator="kind")] | None = None
    fixed_value: Number | list[Number] | None = None
    """For choices that are not varied, such as a rule of the method."""
    range_basis: Basis | None = None
    """What the width of the range rests on, when that is weaker than what the middle rests on."""
    range_reasoning: Text | None = None
    driven_by: dict[Id, Annotated[float, Field(ge=-1, le=1)]] = {}
    """How strongly each shared cause moves it, from -1 to 1."""

    @model_validator(mode="after")
    def _has_one_kind_of_value(self) -> Self:
        numbers = (self.low, self.middle, self.high)
        has_range = any(number is not None for number in numbers)
        given = [has_range, self.probability is not None, self.curve is not None]
        if sum([*given, self.fixed_value is not None]) != 1:
            problem = "it needs exactly one of a range, probability, curve or fixed_value"
            raise rejection("missing_field", problem, "Fill in one of them.")
        if self.fixed_value is not None:
            self._require_one_value_per_period(self.fixed_value)
            if self.driven_by:
                problem = "a fixed value can't be driven by a cause"
                raise rejection("invalid_field", problem, "Give it a range, or drop 'driven_by'.")
        elif len(self.periods) > 1:
            problem = "a range covers a single period"
            raise rejection("invalid_field", problem, "Write one assumption per period.")
        if has_range:
            if self.low is None or self.middle is None or self.high is None:
                problem = "a range needs low, middle and high"
                raise rejection("missing_field", problem, "Fill in all three.")
            _require_rising(self.low, self.middle, self.high)
        if (self.range_basis is None) != (self.range_reasoning is None):
            problem = "'range_basis' and 'range_reasoning' belong together"
            raise rejection("missing_field", problem, "Fill in both.")
        return self


class Forecast(Claim):
    """Something calculated. Its value always comes from the formula."""

    kind: Literal["forecast"] = "forecast"
    formula: Text
    observable: bool
    """True when reality will show the number once the period ends, so the forecast can be scored.
    Sales are observable; the best price is not."""

    @model_validator(mode="before")
    @classmethod
    def _is_not_typed_in(cls, data: Any) -> Any:
        typed = {"value", "low", "middle", "high", "probability", "curve", "fixed_value"}
        if isinstance(data, dict) and (found := sorted(typed & data.keys())):
            problem = f"a forecast can't be given '{found[0]}' by hand"
            fix = "Give it a formula, or make it an Assumption."
            raise rejection("result_typed_in", problem, fix)
        return data


AnyClaim = Annotated[Fact | Actual | Assumption | Forecast, Field(discriminator="kind")]


class Cause(Model):
    """Something that moves several assumptions together, such as the economy."""

    id: Id
    name: Text
    definition: Text


class CauseLink(Model):
    between: tuple[Id, Id]
    correlation: Annotated[float, Field(ge=-1, le=1)]
    reasoning: Text


class Event(Evidence):
    """A yes/no question about the future."""

    id: Id
    name: Text
    question: Text
    """Exact enough that two people would agree on the answer."""
    probability: Chance
    resolves_on: date


class WeightByAnswer(Model):
    """A case weight that depends on the answer to an event."""

    event: Id
    if_yes: Chance
    if_no: Chance


class Change(Model):
    """What a case changes about one assumption, in all its periods.

    Give all of low, middle and high for a new range, or only `middle` to move the range and keep
    its width.
    """

    metric: Id
    low: Number | None = None
    middle: Number | None = None
    high: Number | None = None
    fixed_value: Number | list[Number] | None = None
    reasoning: Text

    @model_validator(mode="after")
    def _is_clear(self) -> Self:
        if self.low is not None and self.middle is not None and self.high is not None:
            _require_rising(self.low, self.middle, self.high)
        elif self.low is not None or self.high is not None:
            problem = "a new range needs low, middle and high"
            raise rejection("missing_field", problem, "Fill in all three, or only the middle.")
        if (self.middle is None) == (self.fixed_value is None):
            problem = "it needs either a middle or a fixed_value"
            raise rejection("missing_field", problem, "Fill in one of them.")
        return self


class Case(Evidence):
    """A named story, with its weight and the assumptions it changes."""

    id: Id
    name: Text
    weight: Chance | WeightByAnswer
    changes: list[Change] = []


class Settlement(Model):
    """The choice between two claims about the same metric and period."""

    metric: Id
    period: Period
    chosen: Id
    rejected: Id
    reasoning: Text
    set_by: Author
    set_on: date


class Decision(Model):
    """The number the graph exists for, and the line it has to stay above."""

    metric: Id
    above: Number
    meaning: Text
    """What it means when the number is above the line."""
    answer_if_above: Answer
    """The answer in a few words, such as "No loan needed"."""
    answer_if_not_above: Answer


class Block(Model):
    """A box in the diagram that holds one or more metrics."""

    id: Id
    label: Text
    metrics: Annotated[list[Id], Field(min_length=1)]
    headline: Id | None = None
    """The metric shown while the block is closed. Defaults to the last one."""
    open: bool = False


class View(Model):
    """How the author wants the graph to be read."""

    blocks: list[Block]
    cases_show: Id | None = None
    """The metric whose value is listed for every case."""


class TemplateStamp(Model):
    """Which fixed method the graph was built with. `Template.verify` compares the two."""

    name: Text
    sha256: Annotated[str, Field(pattern=r"^[0-9a-f]{64}$")]


class Graph(Model):
    """All objects behind one decision."""

    title: Text
    as_of: date
    timeline: Timeline | None = None
    metrics: list[Metric]
    claims: list[AnyClaim]
    causes: list[Cause] = []
    cause_links: list[CauseLink] = []
    events: list[Event] = []
    cases: list[Case] = []
    main_case: Id | None = None
    """The case whose values are shown first. Defaults to the first case."""
    settlements: list[Settlement] = []
    decision: Decision | None = None
    view: View | None = None
    template: TemplateStamp | None = None

    @classmethod
    def read(cls, data: Any) -> Self:
        """Builds a graph from parsed JSON. A rejection lists the problems of all objects."""
        try:
            return cls.model_validate(data)
        except ValidationError as error:
            raise ClaimgraphError(problems_in(error, data)) from None

    @classmethod
    def load(cls, path: Path | str) -> Self:
        return cls.read(json.loads(Path(path).read_text(encoding="utf-8")))

    def to_json(self) -> dict[str, Any]:
        """Plain data without empty fields, for storing and for the Rust core."""
        return self.model_dump(mode="json", exclude_none=True)

    def check(self) -> list[Problem]:
        """Every reason this graph can't be calculated. Empty when it can."""
        return engine.check(self.to_json())

    def calculate(
        self, *, draws: int = engine.DEFAULT_DRAWS, seed: int = engine.DEFAULT_SEED
    ) -> Results:
        """Calculates every forecast. Raises `ClaimgraphError` when a check fails."""
        return Results.model_validate(engine.calculate(self.to_json(), draws=draws, seed=seed))

    def metric(self, metric_id: str) -> Metric:
        for metric in self.metrics:
            if metric.id == metric_id:
                return metric
        raise KeyError(metric_id)

    def claims_for(self, metric_id: str) -> Iterator[Claim]:
        return (claim for claim in self.claims if claim.metric == metric_id)

    def with_shared(self, shared: "Graph") -> "Graph":
        """Adds the beliefs that all subjects share.

        What both graphs hold in the same words is one belief. If they define a metric differently,
        or make different claims about one period, the checks stop the calculation until it is
        settled.
        """
        if not all(metric.scope == "world" for metric in shared.metrics):
            raise ValueError("only metrics with scope 'world' can be shared")
        if self.timeline and shared.timeline and self.timeline != shared.timeline:
            raise ValueError(
                "both graphs need the same timeline, or their formulas mean other years"
            )
        return self.model_copy(
            update={
                "timeline": self.timeline or shared.timeline,
                **{
                    part: _joined(getattr(self, part), getattr(shared, part))
                    for part in ("metrics", "claims", "settlements", "causes", "cause_links")
                },
            }
        )


def _joined[Item](own: list[Item], shared: list[Item]) -> list[Item]:
    return [*own, *(item for item in shared if item not in own)]
