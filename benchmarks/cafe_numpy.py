"""The café from examples/cafe.json in NumPy. The same file runs in Python and in the browser."""

import numpy as np

EDGE = 1.2815515655446004  # from the middle of a normal curve to its 10th or 90th percentile


def curve(random, low, middle, high, draws):
    z = random.standard_normal(draws)
    return middle + z * np.where(z < 0, middle - low, high - middle) / EDGE


def share(random, low, middle, high, draws):
    low, middle, high = (np.log(value / (1 - value)) for value in (low, middle, high))
    return 1 / (1 + np.exp(-curve(random, low, middle, high, draws)))


def summary(values):
    ends = np.percentile(values, [1, 5, 10, 50, 90, 95, 99])
    histogram, _ = np.histogram(values, 32, (ends[0], ends[-1]))
    return [float(values.mean()), *ends.tolist(), *histogram.tolist()]


def cafe(draws):
    """Average, percentiles and histogram of every number that varies. What is left comes last."""
    random = np.random.default_rng(1)
    customers = curve(random, 90, 130, 160, draws)
    spend = curve(random, 5.5, 6.5, 7.2, draws)
    costs = share(random, 0.72, 0.78, 0.86, draws)
    sales = customers * spend * 310
    left = sales * (1 - costs) - 48_000
    return [summary(values) for values in (customers, spend, costs, sales, left)]
