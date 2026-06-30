# Repeat it yourself

Everything that Edge publishes about itself can be checked by someone who does not trust its author. Nobody outside the project has done so yet. If you do, please [open an issue](https://github.com/pizzaparth/edge/issues) with your system, the commit, and what you found, also when every number matches.

You need Rust, Python 3.10 or newer, and nothing else. All data is in the repository.

## Without trusting the engine

`crates/edge/tests/oracle/backtest.py` is a complete backtester in about 400 lines of Python, with its 17 rules written at the top. Read it, or write your own from the same rules. `cases.json` beside it holds 86 markets with prices, dividends, splits, failures, and orders, and what each account should be worth on every day.

```sh
python3 crates/edge/tests/oracle/backtest.py --check   # the cases come from this program
cargo test -p edge --test oracle                       # the engine agrees with them
```

## The same bits

`crates/edge/tests/replay` holds three recorded experiments. This repeats them on your system:

```sh
cargo test -p edge --test replay
```

You can also open them in the browser lab with "Add from a file", and press "Repeat it".

## The studies

Each command writes a file to `bench/results`. The numbers are fixed by their seeds, so git shows a difference if any of them changes. The times are for a laptop with ten cores.

```sh
cargo run --release -p edge-bench -- selection     # under a minute
cargo run --release -p edge-bench -- benchmark     # under a minute
cargo run --release -p edge-bench -- calibration   # about 4 minutes
cargo run --release -p edge-bench -- families      # about 30 minutes
git diff --stat bench/results
```

The workflow "Replicate" does the same on GitHub's machines. It can be started by hand in a fork.

## Try to break it

These would be more useful than another matching run:

- A family of markets without a pattern on which Edge approves more than 5%. Families are in `crates/edge-bench/src/nulls.rs`, and a new one takes about twenty lines.
- A case on which the two backtesters disagree. `make` can create more random ones: change the seed at the top of the Python file.
- Data that nobody here has seen. Write down what you expect first, then run `edge test` or `edge search` with `--data your.csv`.
- An input that makes `cargo fuzz` find a crash.
