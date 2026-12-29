"""The café from examples/cafe.json in Python without any library, one draw at a time."""

from math import exp, log
from random import Random

EDGE = 1.2815515655446004


def curve(random, low, middle, high):
    z = random.gauss(0, 1)
    return middle + z * (middle - low if z < 0 else high - middle) / EDGE


def summary(values):
    values = sorted(values)
    last = len(values) - 1
    ends = [values[round(last * part)] for part in (0.01, 0.05, 0.1, 0.5, 0.9, 0.95, 0.99)]
    histogram = [0] * 32
    step = (ends[-1] - ends[0]) / 32
    for value in values:
        if ends[0] <= value <= ends[-1]:
            histogram[min(31, int((value - ends[0]) / step))] += 1
    return [sum(values) / len(values), *ends, *histogram]


def cafe(draws):
    """Average, percentiles and histogram of every number that varies. What is left comes last."""
    random = Random(1)
    low, middle, high = (log(value / (1 - value)) for value in (0.72, 0.78, 0.86))
    rows = []
    for _ in range(draws):
        customers = curve(random, 90, 130, 160)
        spend = curve(random, 5.5, 6.5, 7.2)
        costs = 1 / (1 + exp(-curve(random, low, middle, high)))
        sales = customers * spend * 310
        rows.append((customers, spend, costs, sales, sales * (1 - costs) - 48_000))
    return [summary(values) for values in zip(*rows, strict=True)]
