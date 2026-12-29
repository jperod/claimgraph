# Claimgraph

A library for building models from first principles, where every number has a reason. Read [README.md](README.md) first.

- **You want to build a model with it:** follow [docs/for-agents.md](docs/for-agents.md). The rest of this file is about
  changing the library.
- **You want to change the library:** read on.

## Commands

You need a recent [uv](https://docs.astral.sh/uv/) (0.5 is too old for `uv.lock`) and [Rust](https://rustup.rs/).

```bash
cargo test --locked -p claimgraph-core   # the core
uv run pytest                            # everything else. The page tests need Google Chrome
cargo fmt && uv run ruff format && uv run ruff check
uv run python examples/coffee_chain.py   # writes examples/coffee_chain.json again
uv run claimgraph draw examples/coffee_chain.json --output examples/output/coffee_chain   # its page and picture
cp examples/output/coffee_chain.{html,png} examples/   # a test fails when the page is old
```

## Rules

- **Everything here is public, with its whole history.** Never commit anything private, such as names, e-mail addresses
  or real models of a person or company. Examples are made up.
- Python checks the form of an entry, such as a missing reason (`models.py`). Everything else belongs in `crates/core`:
  the logic, the calculation and the drawing. The page only calls the core.
- The form of a graph is written down twice, in `models.py` and in `model.rs`. Change both: Rust ignores a field that it
  doesn't know.
- The same graph and seed must keep giving the same numbers. When a change moves a number, say so in the commit and why.
- Every message of a refusal says what is wrong and how to fix it, so that an agent can correct itself.
- Write a test that fails first.
- Say what doesn't work. The tables in the README have to stay true.
- Plain English and short sentences, in the documents and in the code.

## Release

Only the workflow [release.yml](.github/workflows/release.yml) sends packages to PyPI, never a computer of a person.

1. Raise the version in `Cargo.toml` and run `cargo check`, so that `Cargo.lock` follows. Add it to `CHANGELOG.md`,
   commit and push.
2. Rehearse: start the workflow `release` by hand on GitHub. It builds and tests every package, and uploads nothing.
3. Publish a release on GitHub with the tag `v` and the version, such as `v0.1.1`. The packages are on PyPI a few
   minutes later.

A version on PyPI can never be uploaded again, not even after it was deleted. When something is wrong, raise the
version.

## Dependencies

- Use as few as possible. A dependency for one small check in a test isn't worth its risk.
- Update when there is a security fix, or about once a month: `cargo update` and `uv lock --upgrade`, then all checks.
- Don't take a version that is less than a week old, unless it fixes a security problem. Bad releases are usually found
  in their first days.
- When an update brings in a package that wasn't there before, look up who makes it.
- After every change of `Cargo.lock`, run `uv run release/licenses.py`. It collects the license texts that go into the
  packages, and stops at a license that nobody has checked yet.
