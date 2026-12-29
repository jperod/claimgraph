"""A fixed method that each subject, such as a shop, fills in but can't change."""

import hashlib
import json
from collections.abc import Sequence
from dataclasses import dataclass
from datetime import date
from typing import Any

from claimgraph.errors import ClaimgraphError, Problem
from claimgraph.models import (
    Actual,
    AnyClaim,
    Case,
    Cause,
    CauseLink,
    Forecast,
    Graph,
    Metric,
    TemplateStamp,
    Timeline,
)


@dataclass(frozen=True)
class Template:
    """The metrics, formulas and causes of a method.

    `claims` are the method's own formulas and fixed choices. A subject supplies claims for all
    other metrics. It can add its own metrics and formulas below them, which is how a plain guess is
    later replaced by its causes.
    """

    name: str
    metrics: Sequence[Metric]
    claims: Sequence[AnyClaim]
    causes: Sequence[Cause] = ()
    cause_links: Sequence[CauseLink] = ()
    timeline: Timeline | None = None

    @property
    def stamp(self) -> TemplateStamp:
        """The same in every graph, because it counts periods instead of naming dates."""
        periods = self.timeline.periods if self.timeline else []

        def places(claim: AnyClaim) -> list[int | None]:
            return [periods.index(p) if p in periods else None for p in claim.periods]

        parts = (self.metrics, self.claims, self.causes, self.cause_links)
        method = [
            [part.model_dump(mode="json", exclude_none=True, exclude={"period"}) for part in group]
            for group in parts
        ]
        method.append([places(claim) for claim in self.claims])
        method.append([self.timeline.first_index if self.timeline else None, len(periods)])
        text = json.dumps(method, sort_keys=True)
        return TemplateStamp(name=self.name, sha256=hashlib.sha256(text.encode()).hexdigest())

    def fill(
        self,
        *,
        title: str,
        as_of: date,
        claims: Sequence[AnyClaim],
        metrics: Sequence[Metric] = (),
        causes: Sequence[Cause] = (),
        cause_links: Sequence[CauseLink] = (),
        cases: Sequence[Case] = (),
        **rest: Any,
    ) -> Graph:
        """Joins the method with a subject's claims. Rejects claims that would change the method."""
        if problems := self._changes_to_method(claims, cases):
            raise ClaimgraphError(problems)
        return Graph(
            title=title,
            as_of=as_of,
            timeline=self.timeline,
            metrics=[*self.metrics, *metrics],
            claims=[*claims, *self.claims],
            causes=[*self.causes, *causes],
            cause_links=[*self.cause_links, *cause_links],
            cases=cases,
            template=self.stamp,
            **rest,
        )

    def verify(self, graph: Graph) -> list[Problem]:
        """Compares a stored graph with the method, so an edited file can't pass as the original."""
        fix = "Restore the original, or build the graph again."
        if graph.template != self.stamp:
            problem = f"it was not built with this version of '{self.name}'"
            return [Problem("template_changed", "template", problem, fix)]
        expected = [*self.metrics, *self.claims, *self.causes, *self.cause_links]
        found = [*graph.metrics, *graph.claims, *graph.causes, *graph.cause_links]
        added = [claim for claim in graph.claims if claim not in self.claims]
        problems = self._changes_to_method(added, graph.cases)
        if graph.timeline != self.timeline:
            problem = "it differs from the template"
            problems.append(Problem("template_changed", "timeline", problem, fix))
        named = {problem.object for problem in problems}
        missing = dict.fromkeys(_name(part) for part in expected if part not in found)
        return problems + [
            Problem("template_changed", name, "it differs from the template", fix)
            for name in missing
            if name not in named
        ]

    def _changes_to_method(
        self, claims: Sequence[AnyClaim], cases: Sequence[Case]
    ) -> list[Problem]:
        """What a subject would change. It may only replace a forecast by what really happened."""
        fixed = {(claim.metric, period): claim for claim in self.claims for period in claim.periods}

        def is_allowed(claim: AnyClaim, by_method: AnyClaim | None) -> bool:
            if by_method is None:
                return True
            is_forecast = isinstance(by_method, Forecast) and by_method.observable
            return isinstance(claim, Actual) and is_forecast

        changed = {
            claim.metric
            for claim in claims
            for period in claim.periods
            if not is_allowed(claim, fixed.get((claim.metric, period)))
        }
        decided = {claim.metric for claim in self.claims}
        changed |= {
            change.metric for case in cases for change in case.changes if change.metric in decided
        }
        return [
            Problem(
                "template_changed",
                metric,
                f"the template '{self.name}' decides it",
                "Remove the claim or change, and change the inputs of the formula instead.",
            )
            for metric in sorted(changed)
        ]


def _name(part: Any) -> str:
    return getattr(part, "id", None) or getattr(part, "metric", None) or "cause link"
