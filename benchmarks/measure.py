"""Measures the numbers in docs/performance.md, and draws its chart. Needs Google Chrome.

    uv run --with numpy python benchmarks/measure.py

The first run downloads Pyodide, which is Python for the browser, into benchmarks/cache.
"""

import json
import math
import platform
import shutil
import statistics
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

import cafe_numpy
import cafe_plain
import numpy
from playwright.sync_api import sync_playwright

from claimgraph import Graph, Record, engine

HERE = Path(__file__).parent
CACHE = HERE / "cache"
PYODIDE = "https://cdn.jsdelivr.net/pyodide/v314.0.8/full/"
PORT = 8765
DRAWS = (10_000, 100_000, 1_000_000)
# The page waits for its core, and then calculates the café as after a click on "Recalculate".
CALCULATE = """async () => {
  while (!core) await new Promise((wake) => setTimeout(wake, 1));
  const options = { draws: 10000, seed: 1 };
  const calculate = () => ask({ command: "calculate", graph, options }).content;
  calculate();
  const first = performance.now();
  let again = Infinity;
  for (let round = 0; round < 10; round++) {
    const start = performance.now();
    calculate();
    again = Math.min(again, performance.now() - start);
  }
  return { first, again };
}"""


def download() -> list[Path]:
    """The files that a page with NumPy has to load."""
    CACHE.mkdir(exist_ok=True)

    def get(name: str) -> Path:
        if not (CACHE / name).exists():
            urllib.request.urlretrieve(PYODIDE + name, CACHE / name)
        return CACHE / name

    packages = json.loads(get("pyodide-lock.json").read_text())["packages"]
    names = ["pyodide.mjs", "pyodide.asm.mjs", "pyodide.asm.wasm", "python_stdlib.zip"]
    return [get(name) for name in [*names, packages["numpy"]["file_name"]]]


def pages(cafe: Graph) -> dict[str, dict[str, float]]:
    """Milliseconds to the first answer after opening the page, and to a later one.

    Each is the middle of five visits.
    """
    for name in ("numpy.html", "cafe_numpy.py"):
        shutil.copy(HERE / name, CACHE)
    ours = Record.of(cafe).save(CACHE / "cafe").page.as_uri()
    theirs = f"http://127.0.0.1:{PORT}/numpy.html"
    serve = [sys.executable, "-m", "http.server", str(PORT), "--bind", "127.0.0.1"]
    server = subprocess.Popen([*serve, "--directory", str(CACHE)], stderr=subprocess.DEVNULL)
    found: dict[str, list[dict[str, float]]] = {"claimgraph": [], "numpy": []}
    try:
        time.sleep(1)
        with sync_playwright() as driver:
            browser = driver.chromium.launch(channel="chrome")
            for _ in range(5):
                for name, address in (("claimgraph", ours), ("numpy", theirs)):
                    context = browser.new_context()
                    page = context.new_page()
                    page.goto(address)
                    if name == "numpy":
                        page.wait_for_function("window.done")
                    found[name].append(
                        page.evaluate(CALCULATE if name == "claimgraph" else "window.done")
                    )
                    context.close()
            browser.close()
    finally:
        server.terminate()
    return {
        name: {key: statistics.median(one[key] for one in tries) for key in tries[0]}
        for name, tries in found.items()
    }


def fastest(run) -> tuple[float, float]:
    """The shortest of three tries in milliseconds, and the average that it found."""
    tries = []
    for _ in range(3):
        start = time.perf_counter()
        answer = run()
        tries.append((time.perf_counter() - start) * 1000)
    return min(tries), answer


def simulations(cafe: Graph, draws: int) -> dict[str, float]:
    """Milliseconds for each of the three, which have to find the same average."""
    graph = cafe.to_json()

    def claimgraph() -> float:
        results = engine.calculate(graph, draws=draws, seed=1)
        return results["metrics"]["left_over"]["periods"][0]["spread"]["average"]

    found = {
        "claimgraph": fastest(claimgraph),
        "numpy": fastest(lambda: cafe_numpy.cafe(draws)[-1][0]),
        "plain": fastest(lambda: cafe_plain.cafe(draws)[-1][0]),
    }
    averages = [average for _, average in found.values()]
    # One draw is about 19,000 away from the average, so two averages differ by chance alone.
    by_chance = 19_000 * math.sqrt(2 / draws)
    assert max(averages) - min(averages) < 5 * by_chance, f"they don't agree: {averages}"
    return {name: milliseconds for name, (milliseconds, _) in found.items()}


def measure() -> dict[str, dict]:
    cafe = Graph.load(HERE.parent / "examples" / "cafe.json")
    numpy_bytes = sum(file.stat().st_size for file in download())
    opened = pages(cafe)
    return {
        "measured_with": {
            "system": platform.system(),
            "python": platform.python_version(),
            "numpy": numpy.__version__,
            "pyodide": PYODIDE.split("/v")[1].split("/")[0],
        },
        "page_megabytes": {
            "claimgraph": len(engine.browser_module()) / 1e6,
            "numpy": numpy_bytes / 1e6,
        },
        "page_first_answer_ms": {name: one["first"] for name, one in opened.items()},
        "page_later_answer_ms": {name: one["again"] for name, one in opened.items()},
        "python_ms": {str(draws): simulations(cafe, draws) for draws in DRAWS},
    }


NAMES = {"claimgraph": "Claimgraph (Rust)", "numpy": "NumPy", "plain": "Plain Python"}
STYLE = """
  text { font: 13px system-ui, -apple-system, "Segoe UI", sans-serif; fill: #191919 }
  .title { font-size: 15px; font-weight: 600 } .value { font-weight: 600 }
  .name { text-anchor: end; fill: #666 } .axis { stroke: #d9d9d9 }
  .claimgraph { fill: #257de0 } .numpy, .plain { fill: #b8b8b8 }
"""


def draw(results: dict[str, dict]) -> str:
    """Three small bar charts below each other. Each has its own scale, because the units differ."""
    left, room, y = 190, 400, 40
    parts = []

    def seconds(times: dict[str, float]) -> dict[str, float]:
        return {name: time / 1000 for name, time in times.items()}

    panels = [
        ("Calculation code inside the page", "MB", results["page_megabytes"]),
        (
            "From opening the page to the first answer",
            "s",
            seconds(results["page_first_answer_ms"]),
        ),
        ("1,000,000 simulations in Python", "s", seconds(results["python_ms"]["1000000"])),
    ]
    for title, unit, bars in panels:
        parts.append(f'<text x="24" y="{y}" class="title">{title}</text>')
        parts.append(f'<path class="axis" d="M{left} {y + 14}v{30 * len(bars) + 2}"/>')
        for name, value in bars.items():
            y += 30
            width = room * value / max(bars.values())
            label = "NumPy, with Python" if name == "numpy" and "plain" not in bars else NAMES[name]
            digits = 0 if value >= 9.5 else 1 if value >= 0.95 else 2
            amount = f"{value:.{digits}f} {unit}"
            end = left + width + 8
            # Square where the bar starts, round where it ends.
            shape = f"M{left} {y - 9}h{width - 4:.1f}q4 0 4 4v10q0 4 -4 4h-{width - 4:.1f}z"
            parts += [
                f'<text x="{left - 12}" y="{y + 4}" class="name">{label}</text>',
                f'<path class="{name}" d="{shape}"/>',
                f'<text x="{end:.1f}" y="{y + 4}" class="value">{amount}</text>',
            ]
        y += 58
    size = f'width="680" height="{y - 30}"'
    background = f'<rect {size} rx="8" fill="#fff"/>'
    content = "\n".join([f"<style>{STYLE}</style>", background, *parts])
    return f'<svg xmlns="http://www.w3.org/2000/svg" {size}>\n{content}\n</svg>\n'


if __name__ == "__main__":
    found = measure()
    (HERE / "results.json").write_text(json.dumps(found, indent=2) + "\n")
    (HERE.parent / "docs" / "performance.svg").write_text(draw(found))
    print(json.dumps(found, indent=2))
