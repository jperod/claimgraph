"""Command line: check, calculate, draw and publish a graph stored as JSON."""

import argparse
import io
import json
import sys
from collections.abc import Callable
from pathlib import Path

from claimgraph.engine import DEFAULT_DRAWS, DEFAULT_SEED, LARGEST_SEED, format_values
from claimgraph.errors import ClaimgraphError
from claimgraph.models import Graph
from claimgraph.record import Record


def main(arguments: list[str] | None = None) -> int:
    for stream in (sys.stdout, sys.stderr):
        # On Windows a pipe has an old character set, and printing would stop at a letter it lacks.
        if isinstance(stream, io.TextIOWrapper) and not stream.isatty():
            stream.reconfigure(encoding="utf-8")
    options = _parser().parse_args(arguments)
    try:
        return options.run(options)
    except ClaimgraphError as error:
        print(f"Rejected, {len(error.problems)} to fix:", file=sys.stderr)
        print(error, file=sys.stderr)
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
    except RecursionError:
        print("the file has too many levels inside each other", file=sys.stderr)
    return 1


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="claimgraph", description=__doc__)
    commands = parser.add_subparsers(required=True, metavar="command")

    def command(name: str, run, text: str) -> argparse.ArgumentParser:
        added = commands.add_parser(name, help=text, description=text)
        added.add_argument("graph", type=Path, help="JSON file with a graph, or a saved record")
        added.set_defaults(run=run)
        return added

    command("check", _check, "List every reason the graph would be rejected.")
    calculate = command("calculate", _calculate, "Print the answer and what could change it.")
    draw = command("draw", _draw, "Write a draft: record, page and picture.")
    publish = command(
        "publish", _draw, "Write the final record, page and picture. They stay fixed."
    )
    for added in (calculate, draw, publish):
        added.add_argument("--draws", type=_whole_number(1), default=DEFAULT_DRAWS)
        added.add_argument("--seed", type=_whole_number(0, LARGEST_SEED), default=DEFAULT_SEED)
    for added, is_draft in ((draw, True), (publish, False)):
        added.set_defaults(is_draft=is_draft)
        added.add_argument("--output", type=Path, required=True, help="path without an extension")
        added.add_argument(
            "--png-text", type=_key_and_value, action="append", default=[], metavar="KEY=VALUE"
        )
    return parser


def _whole_number(lowest: int, highest: int | None = None) -> Callable[[str], int]:
    def read(text: str) -> int:
        # The length is checked first, because Python refuses to read thousands of digits.
        if not text.isdecimal() or len(text) > 20 or int(text) < lowest:
            raise argparse.ArgumentTypeError(f"'{text}' is not a whole number from {lowest}")
        if highest is not None and int(text) > highest:
            raise argparse.ArgumentTypeError(f"'{text}' is more than {highest}")
        return int(text)

    return read


def _key_and_value(text: str) -> tuple[str, str]:
    key, equals, value = text.partition("=")
    if not key or not equals:
        raise argparse.ArgumentTypeError(f"'{text}' is not KEY=VALUE")
    return key, value


def _load(path: Path) -> Graph:
    data = json.loads(path.read_text(encoding="utf-8"))
    is_record = isinstance(data, dict) and "graph" in data
    return Record.load(path).graph if is_record else Graph.read(data)


def _check(options: argparse.Namespace) -> int:
    if problems := _load(options.graph).check():
        raise ClaimgraphError(problems)
    print("No problems found.")
    return 0


def _calculate(options: argparse.Namespace) -> int:
    graph = _load(options.graph)
    results = graph.calculate(draws=options.draws, seed=options.seed)
    names = {item.id: item.name for item in (*graph.metrics, *graph.events)}
    if not (decision := results.decision):
        print(f"Calculated {len(results.metrics)} metrics. The graph names no decision.")
        return 0
    unit = graph.metric(decision.metric).unit
    [value] = format_values([([decision.value], unit)])
    stated = graph.decision
    answer = stated.answer_if_above if decision.is_above else stated.answer_if_not_above
    print(f"{answer}. {names[decision.metric]}: {value}")
    spread = results.metrics[decision.metric].periods[-1].spread
    if spread and unit != "yes/no":
        ends = [spread.percentile_10, spread.percentile_90]
        span, average = format_values([(ends, unit), ([spread.average], unit)])
        print(f"80% range: {span}, expected value {average}")
    print()
    print("If only one of these is wrong (low to high):")
    for test in results.break_test:
        [span] = format_values([([test.decision_at_low, test.decision_at_high], unit)])
        is_only = sum(other.id == test.id for other in results.break_test) == 1
        period = "" if is_only or not test.period else f" ({test.period.end})"
        mark = "  changes the answer" if test.flips_answer else ""
        print(f"  {names[test.id]}{period}: {span}{mark}")
    return 0


def _draw(options: argparse.Namespace) -> int:
    graph = _load(options.graph)
    if graph.template and not options.is_draft:
        # Only the code that holds the template can tell whether its formulas were changed.
        raise ValueError(
            f"this graph is built with the template '{graph.template.name}'; publish it from the"
            " program that has the template, after Template.verify"
        )
    record = Record.of(graph, draws=options.draws, seed=options.seed)
    record = record.model_copy(update={"is_draft": options.is_draft})
    for path in record.save(options.output, png_text=dict(options.png_text)):
        print(path)
    return 0


if __name__ == "__main__":
    sys.exit(main())
