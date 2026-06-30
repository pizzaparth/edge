# Changelog

## 1.0.0

First release of Edge, a research lab that invents trading strategies and then does all it can to prove they were lucky. It never places a trade.

- Search for strategies with genetic programming, or write your own in a small language with its own compiler
- An editor that suggests what can come next, and a guide to the whole language beside it
- A referee that counts every attempt: deflated Sharpe ratio, probability of backtest overfitting, superior predictive ability, leaks, regimes, costs, and years that the search never saw
- Six ways to combine strategies, and scans for pairs, leads, predictors, and common factors
- Experiments that repeat bit for bit, with reports in one HTML file
- A command line and a browser lab, both on the same Rust engine
- Currencies, energy, and US Treasury yields since 1999, and an importer for your own daily prices

**Results.** On 1,000 simulated markets with nothing to find, a standard significance test approved a strategy in 71.2% and Edge in none. When a strong pattern was hidden, Edge found it in 94%. It misses weak patterns, which is the price of almost no false alarms. Of 2,000 strategies tried on real markets, none survived.

**Install.** Download the archive for your system, unpack it, and run `edge lab` from its folder. Nothing else is needed. The programs are not signed, so macOS blocks a copy that was downloaded with a browser. This avoids it:

```sh
curl -L https://github.com/pizzaparth/edge/releases/download/v1.0.0/edge-macos-arm64.tar.gz | tar xz
./edge/edge lab
```
