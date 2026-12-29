"""Rejections, written so that an agent can correct its own entry."""

from collections.abc import Iterable
from typing import Any, NamedTuple

from pydantic import ValidationError
from pydantic_core import PydanticCustomError


class Problem(NamedTuple):
    check: str
    """The rule that was broken, such as `missing_source`."""
    object: str
    problem: str
    fix: str

    def __str__(self) -> str:
        return f"[{self.check}] {self.object}: {self.problem}. {self.fix}"


class ClaimgraphError(ValueError):
    """The graph was rejected. `problems` lists every reason at once."""

    def __init__(self, problems: Iterable[Problem]) -> None:
        self.problems = list(problems)
        super().__init__("\n".join(str(problem) for problem in self.problems))


def rejection(check: str, problem: str, fix: str) -> PydanticCustomError:
    """An error for a Pydantic validator that keeps the parts of a `Problem` apart."""
    context = {"problem": problem, "fix": fix}
    return PydanticCustomError(check, "{problem}. {fix}", context)


def problems_in(error: ValidationError, data: Any) -> list[Problem]:
    """Translates Pydantic's errors, naming each object by its id where it has one."""
    by_path: dict[tuple[str | int, ...], Any] = {}
    for detail in error.errors(include_url=False):
        by_path.setdefault(_path(detail, data), detail)
    # Where several types are allowed, Pydantic reports the errors of each. The error that lies
    # deepest belongs to the type that was meant, and of equals the first is enough.
    above = {path[:length] for path in by_path for length in range(len(path))}
    return [_problem(detail, path, data) for path, detail in by_path.items() if path not in above]


def _path(detail: Any, data: Any) -> tuple[str | int, ...]:
    """The error's place in the data. Pydantic also lists the names of types, which are left out."""
    path = []
    value = data
    for step in detail["loc"]:
        try:
            value = value[step]
        except (KeyError, IndexError, TypeError):
            continue
        path.append(step)
    if detail["type"] == "missing":
        path.append(detail["loc"][-1])
    return tuple(path)


def _problem(detail: Any, path: tuple[str | int, ...], data: Any) -> Problem:
    name, field, value = "graph", "", data
    for step in path:
        value = value.get(step) if isinstance(value, dict) else value[step]
        if isinstance(value, dict) and (found := value.get("id") or value.get("metric")):
            name, field = str(found), ""
        elif isinstance(step, int):
            place = f"{field}[{step}]"
            name, field = place if name == "graph" else f"{name}, {place}", ""
        else:
            field = step
    context = detail.get("ctx", {})
    if "fix" in context:
        return Problem(detail["type"], name, context["problem"], context["fix"])
    if detail["type"] == "missing":
        return Problem("missing_field", name, f"'{field}' is missing", f"Fill in '{field}'.")
    if detail["type"].startswith("union_tag"):
        kinds = context.get("expected_tags")
        fix = f"Use one of {kinds}." if kinds else "Fill in 'kind'."
        return Problem("invalid_field", name, "its 'kind' is missing or unknown", fix)
    is_limit = detail["type"] in ("greater_than_equal", "less_than_equal")
    check = "outside_limits" if is_limit else "invalid_field"
    message = detail["msg"]
    if message[1:2].islower():  # not a word such as "URL"
        message = message[0].lower() + message[1:]
    if not field:
        return Problem(check, name, message, "Correct it.")
    if detail["type"] == "dict_type":
        return Problem(check, name, f"'{field}': {message}", 'Write it as {"name": value}.')
    return Problem(check, name, f"'{field}': {message}", f"Correct '{field}'.")
