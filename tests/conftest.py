import json
import runpy
from pathlib import Path
from typing import Any

import pytest

from claimgraph import Graph

EXAMPLE = Path(__file__).parents[1] / "examples" / "coffee_chain.py"


@pytest.fixture(scope="session")
def coffee() -> Graph:
    return runpy.run_path(str(EXAMPLE))["GRAPH"]


@pytest.fixture
def data(coffee: Graph) -> dict[str, Any]:
    """The coffee chain as JSON data, which a test can break in one place."""
    return json.loads(json.dumps(coffee.to_json()))


def entry(entries: list[dict[str, Any]], name: str) -> dict[str, Any]:
    """The last entry with this id, metric or name."""
    return next(e for e in reversed(entries) if name in (e.get("id"), e.get("metric")))
