# Performance

Claimgraph's core is written in Rust. It is compiled ahead of time, needs no garbage collector, and is both small and fast.
The same code runs in Python as an extension, and in every saved page as 871 kB of WebAssembly. So the same graph and seed
give the same numbers in both, to the last digit.

![Three bar charts that compare Claimgraph with NumPy and plain Python. The tables below have the same numbers.](performance.svg)

## In the page

A saved page calculates by itself, offline. The comparison is the same model in NumPy, which runs in a browser through
[Pyodide](https://pyodide.org/).

|                                 | Claimgraph | NumPy with Pyodide |
| ------------------------------- | ---------: | -----------------: |
| Calculation code                |    0.87 MB |            16.4 MB |
| First answer after opening      |     0.12 s |              2.1 s |
| Each later answer, 10,000 draws |     1.8 ms |             4.5 ms |

## In Python

Time for one calculation of the model, on one processor core:

|     Draws | Claimgraph |  NumPy | Plain Python |
| --------: | ---------: | -----: | -----------: |
|    10,000 |     1.1 ms | 1.6 ms |        23 ms |
|   100,000 |      11 ms |  13 ms |       258 ms |
| 1,000,000 |     107 ms | 146 ms |        3.0 s |

Claimgraph and NumPy are close, because NumPy's inner loops are compiled code too. Both are more than ten
times faster than plain Python. The time grows in proportion to the draws.

## How many draws are enough?

The random error shrinks with the square root of the number of draws. For the café, whose answer lies between -$18,000 and
$31,000 in 80% of the draws:

|     Draws | Average | Random error of the average |
| --------: | ------: | --------------------------: |
|    10,000 |  $5,942 |                  about $190 |
|   100,000 |  $5,848 |                   about $60 |
| 1,000,000 |  $5,822 |                   about $20 |

The default of 10,000 is enough for most questions. The assumptions are nearly always less certain than that.

## Memory

Every draw of every number that varies is kept, at 8 bytes each. A graph with 100 such numbers takes 80 MB for 100,000 draws.
The limits are 1,000,000 draws and 1 GB. A graph that needs more is refused, with the number of draws that fits.

## Method

- **Model:** [the café](../examples/cafe.json), with three uncertain numbers and two that follow from them. All versions
  calculate the average, seven percentiles and a histogram of all five.
- **What is timed:** for Claimgraph the whole calculation, with its checks and the test of which assumption changes the
  answer. The other two only draw and summarise.
- **Page:** Google Chrome, the middle of five visits, all files already on the computer. Sizes are without compression.
- **Python:** the shortest of three runs.
- **Check:** the averages of all three have to agree within the random error, or the measurement stops.
- **Computer:** Intel Core i7-13700KF, Linux under WSL 2, 29 December 2026. Python 3.12.3, NumPy 2.6.0, Pyodide
  314.0.8, Chrome 148, Rust 1.101.

**Limits:** this is one small model on one computer, with other programs running. The gap to NumPy depends on the model and on how the NumPy version is
written.

To repeat it, which writes [results.json](../benchmarks/results.json) and the chart:

```bash
uv run --with numpy python benchmarks/measure.py
```
