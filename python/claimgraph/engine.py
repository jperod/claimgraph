"""The only place that talks to the compiled Rust core."""

import json
from collections.abc import Iterable, Sequence
from typing import Any

from claimgraph import _core
from claimgraph.errors import ClaimgraphError, Problem

DEFAULT_DRAWS = 10_000
DEFAULT_SEED = 1
LARGEST_SEED = 2**53 - 1
"""JavaScript rounds larger whole numbers, so the page would use other draws."""


def _run(command: str, **content: Any) -> tuple[str, Any]:
    response = json.loads(_core.run(json.dumps({"command": command, **content})))
    [(kind, answer)] = response.items()
    if kind == "unreadable":
        raise ValueError(f"the core refuses the request: {answer}")
    return kind, answer


def check(graph: dict[str, Any]) -> list[Problem]:
    _, problems = _run("check", graph=graph)
    return [Problem(**problem) for problem in problems]


def calculate(graph: dict[str, Any], *, draws: int, seed: int) -> dict[str, Any]:
    kind, answer = _run("calculate", graph=graph, options={"draws": draws, "seed": seed})
    if kind == "problems":
        raise ClaimgraphError(Problem(**problem) for problem in answer)
    return answer


def draw(graph: dict[str, Any], results: dict[str, Any]) -> str:
    """The first view as a picture."""
    return _run("draw", graph=graph, results=results, options={"style": "picture"})[1]


def format_values(values: Iterable[tuple[Sequence[float | None], str]]) -> list[str]:
    """Writes values with their units the way the diagram does.

    Two numbers make a range, and `None` becomes "no answer".
    """
    return _run("format", values=list(values))[1]


def page_colours() -> str:
    return _run("page_colours")[1]


def png(svg: str, *, scale: float = 2.0) -> bytes:
    return bytes(_core.png(svg, scale))


def browser_module() -> bytes:
    return bytes(_core.browser_module())


def fonts() -> list[tuple[int, bytes]]:
    return [(weight, bytes(data)) for weight, data in _core.fonts()]
