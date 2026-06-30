# Edge

A research lab that invents trading strategies and then does all it can to prove they were lucky.

![2,000 dice in the air, one for each strategy that Edge tried](docs/landing.webp)

Try enough strategies and one of them will look brilliant by accident. Most backtesting tools help you find that one. Edge counts every attempt, works out what luck alone would have reached, and rejects anything that does not clearly beat it.

The engine is Rust, written from scratch: market data, statistics, a strategy language with its own compiler, two simulators, a genetic search, and a referee. It runs as a command-line tool and, compiled to WebAssembly, inside your browser. There is no server and no account, and it never places a trade.

## Results

`make bench` regenerates every number here.

**Does the referee work?** Edge ran its whole search on 1,000 simulated markets with nothing to find, and on 200 markets for each strength of a hidden pattern. The standard test is a 95% significance test on the best strategy.

| Hidden pattern | Standard test approves | Edge approves |
|---|---|---|
| None | 71.2% | 0% (95% upper bound: 0.38%) |
| 0.01 | 82% | 0% |
| 0.02 | 91.5% | 17% |
| 0.03 | 97.5% | 48% |
| 0.04 | 99.5% | 66.5% |
| 0.06 | 100% | 94% |

The price of almost no false alarms is that Edge misses weak patterns.

**What about real markets?** Edge tried 2,000 strategies on currencies, energy, and US Treasury yields from 1999 to 2026.

| Still standing | Strategies |
|---|---|
| Tried | 2,000 |
| Made money after trading costs | 1,579 |
| Made money in two separate periods | 361 |
| Clearly better than luck | 0 |

A standard significance test, applied to each one alone, would have approved 851. The strategy that the search picked had a Sharpe ratio of 0.57, and −0.58 in the years that were locked away from it.

**Is it fast?** On an Apple silicon laptop, a search of 1,000 strategies over 20 assets and 7,165 days takes 1.4 seconds.

## Run it

Download the archive for your system from the [latest release](https://github.com/pizzaparth/edge/releases/latest), unpack it, and run `edge lab` from its folder. It needs nothing else. On macOS, this avoids the warning about unsigned programs:

```sh
curl -L https://github.com/pizzaparth/edge/releases/latest/download/edge-macos-arm64.tar.gz | tar xz
./edge/edge lab
```

### From the source

You need Rust and Node.js 22 or newer.

```sh
git clone https://github.com/pizzaparth/edge && cd edge
make setup lab
```

This opens the lab on http://localhost:4310 and keeps experiments as files in `runs/`. The same lab also works as a static website, with experiments kept in the browser.

### On Vercel

Import the repository and deploy. `vercel.json` holds every setting, so keep the root directory and the presets as they are. There are no environment variables and no functions. The engine is already compiled in the repository, so Vercel does not need Rust.

The command line does everything the lab does:

```sh
cargo run --release -p edge-cli -- test examples/trend.edge
cargo run --release -p edge-cli -- search --help
```

## The language

```
strategy "Twelve-month trend"
because "Markets that rose over the past year tend to keep rising."

let trend = close / lag(close, 252) - 1
let risk  = std(returns(close), 63)

signal trend / risk

portfolio {
  volatility 10%
  rebalance weekly
  cost 2bps
}
```

The editor suggests what can come next while you type. A guide beside it explains every function and setting, and each example can be clicked into place.

- **Seeing the future does not compile.** `lag(close, -1)` is an error. A second test cuts the data short and checks that the past did not change.
- **Values have dimensions.** `close + volume` is an error.
- **Two backends give the same bits.** A vectorised interpreter runs the search. A second backend writes WebAssembly byte by byte. Property tests on random programs compare the two.

## How it works

| Crate | Role |
|---|---|
| `crates/edge` | The engine: `data`, `math`, `lang`, `backtest`, `validity`, `portfolio`, `discovery`, `lab` |
| `crates/edge-cli` | The `edge` command and the local lab server |
| `crates/edge-web` | The engine as a WebAssembly module, with no binding generator |
| `crates/edge-bench` | The calibration study and the speed measurements |
| `web` | Landing page, playground, and lab, in React and TypeScript. It draws and never calculates a result. |

- **Every attempt counts.** The deflated Sharpe ratio, the probability of backtest overfitting, and the superior predictive ability test all use the full search, not only the winner.
- **The last fifth of the data is locked.** Search never sees it. A test opens it and records that.
- **Experiments repeat exactly.** Each one stores its data hash, seed, and settings. Mathematical functions come from one portable library, so a laptop and a browser give the same bits.
- **The mathematics is checked** against SciPy, statsmodels, scikit-learn, and arch.

`make check` runs every fast check, and `make test-browser` tests the website. [dev.md](dev.md) holds the plan, the decisions, and the log.

## Data and limits

The built-in data comes from the European Central Bank, the Federal Reserve, and the US Energy Information Administration. [PROVENANCE.md](data/macro/PROVENANCE.md) lists sources and terms. Energy prices are spot prices, bond returns are estimated from yields, and the assets were chosen with hindsight. You can load your own daily prices from a CSV file, which stays on your computer.

"Survives" is the best verdict Edge gives. It means that the strategy was not rejected. It does not mean that it will make money.

## Licence

MIT
