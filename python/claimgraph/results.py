"""What a calculation returns. The shapes match `analysis.rs`."""

from typing import Literal

from pydantic import BaseModel, ConfigDict

Kind = Literal["fact", "actual", "assumption", "forecast"]


class ResultModel(BaseModel):
    model_config = ConfigDict(extra="forbid", frozen=True)


class ResultPeriod(ResultModel):
    start: str | None = None
    end: str


class Histogram(ResultModel):
    from_: float
    to: float
    shares: list[float]

    model_config = ConfigDict(
        extra="forbid", frozen=True, alias_generator=lambda name: name.rstrip("_")
    )


class Spread(ResultModel):
    """The range of a value over all random draws."""

    percentile_5: float
    percentile_10: float
    percentile_50: float
    percentile_90: float
    percentile_95: float
    average: float
    """For a yes/no value this is the chance of yes."""
    histogram: Histogram | None


class PeriodResult(ResultModel):
    period: ResultPeriod
    kind: Kind
    value: float
    """The main case, with every assumption at its middle."""
    by_case: list[float] | None
    """One value per case, or `None` when all cases agree."""
    spread: Spread | None
    """`None` when the value is certain, or is an average over cases."""


class MetricResult(ResultModel):
    kind: Kind
    """What the latest period is. Past sales are facts while future sales are forecasts."""
    inputs: list[str]
    averages_over_cases: bool
    periods: list[PeriodResult]


class CaseWeight(ResultModel):
    id: str
    name: str
    weight: float


class DecisionResult(ResultModel):
    metric: str
    value: float
    above: float
    is_above: bool


class BreakTest(ResultModel):
    """What the decision becomes when this one assumption is wrong and all others are right."""

    id: str
    is_event: bool
    period: ResultPeriod | None
    """Which of the metric's periods was tested. `None` for an event."""
    low: float
    middle: float
    high: float
    decision_at_low: float | None
    """`None` when the decision has no answer there."""
    decision_at_high: float | None
    swing: float
    """The largest difference between the decisions at low, middle and high."""
    flips_answer: bool
    """Also true when the decision has no answer at one of the ends."""
    break_even_value: float | None
    """The value at which the answer changes. `None` when it is too unlikely to matter."""
    chance_beyond_break_even: float | None


class UnsolvedCount(ResultModel):
    cases: list[str]
    """Names of the cases that have no answer with every assumption at its middle."""
    draws: int


class Results(ResultModel):
    cases: list[CaseWeight]
    metrics: dict[str, MetricResult]
    decision: DecisionResult | None
    break_test: list[BreakTest]
    draws: int
    seed: int
    unsolved: dict[str, UnsolvedCount]
    """Metrics whose goal seek found no answer in some cases or draws and used a bound."""

    def value(self, metric: str, *, case: str | None = None) -> float:
        """The value of a metric with a single period, in the main case or in the one named."""
        [only] = self.metrics[metric].periods
        if case is None or only.by_case is None:
            return only.value
        return only.by_case[[entry.id for entry in self.cases].index(case)]

    def spread(self, metric: str) -> Spread:
        [only] = self.metrics[metric].periods
        if only.spread is None:
            raise ValueError(f"'{metric}' has no range")
        return only.spread
