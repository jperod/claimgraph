# Roadmap

The goal: people and AI agents can use Claimgraph to build models from first principles, where every number has a reason.
The order can change.

## Finding out who was right

Claimgraph makes reasoning clear. It can't say yet whether somebody was right. In this order:

- [ ] **Lock before calculating.** Save the inputs with a fingerprint, and show later what changed: ranges, fixed numbers,
      the weights of the cases and formulas.
- [ ] **Score forecasts** against what happened, also whether the ranges were too narrow.
- [ ] **Count the fitted share.** How much of the answer rests on numbers that were worked back from a known answer?

## Easier to read

A fresh AI agent used Claimgraph with only these documents, and asked for:

- [ ] **The chance of "yes".** `calculate` shows a range. "The café earns its rent in 6 of 10 draws" would be clearer.
- [ ] **Two assumptions that are wrong together**, not only one at a time
- [ ] **Choices side by side**, such as four or eight helpers, without copying the file
- [ ] Shared causes in the picture
- [ ] A mark on sources that nobody opened, also for assumptions

## Easier to start

- [ ] Ready-made packages for Linux, macOS and Windows, so that users don't need Rust. They have to include the
      license texts of the Rust libraries inside, and must not name the folders of the computer that built them
- [ ] A tutorial for people: "sales grow 10%" becomes shops × customers × price, in about ten steps
- [ ] How to read a result: what is fact, what is guess, and what could change the answer
- [ ] A story: a model in which every number had a source, and the answer was still wrong
- [ ] `claimgraph guide` prints the guide for agents, so that they find it after installing only the package

## The library itself

- [ ] Use several processor cores. In a test, six of them made a large model about three times faster
- [ ] A million draws for large models too. Today every draw stays in memory, so a graph of 600 numbers stops at about
      200,000
- [ ] Write down the form of a graph once. Today it is in Python and in Rust, and they can drift apart
- [ ] A stable file format, and version 1.0
