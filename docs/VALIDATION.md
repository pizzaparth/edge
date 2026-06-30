# How Edge is checked

Edge tells people that their strategies are probably luck. That claim needs evidence of its own. This file says what was tested, what was decided before the results were known, and what came out.

## Protocol

Written before the first full run of each study. The commit that adds this section contains no results.

### 1. False alarms on markets that Edge did not make

Edge has a simulator, but it was written together with the referee. The study therefore uses ten more families of markets from `crates/edge-bench/src/nulls.rs`, which share only the random numbers and the data format with the engine. In nine of them no rule can have an expected profit: every price at which an order can fill is as likely to rise as to fall, on average, whatever happened before.

| Family | What it tests |
|---|---|
| Independent normal returns | The textbook case |
| Heavy tails | Student t with three degrees of freedom |
| Volatility clustering | A separate GARCH process for each asset, with a leverage effect |
| Autocorrelated prices | Closes that bounce between bid and ask, or lag behind. Orders fill at the true price, so nobody can earn it. |
| One dominant factor | One factor explains 80% of each asset |
| Regime changes | Months in which risk triples and everything moves together |
| Missing data | Missing days, long gaps, late listings |
| Shuffled real markets | Real days of the macro data in random order, without their average return |
| All of these at once | Tails, clustering, autocorrelation, a factor, regimes, and gaps |
| Only survivors listed | Wrong on purpose: companies that lost 60% are left out |

Each family gets 1,000 markets without a pattern, and 200 for each of two pattern strengths, 0.03 and 0.06. On each market Edge searches 150 strategies, repeats the search at earlier dates, picks one, and judges it. Seeds are 1000 and up.

- **Claim to be tested.** In each of the nine honest families, Edge approves a strategy in fewer than 5% of markets. The claim holds for a family if the upper end of the 95% range is below 5%.
- **Survivors.** We expect the prices alone to fool the referee, because the locked years are too good as well. A list of companies without any failure can therefore never be approved. The study also reports what would have happened without that rule.
- Every family is published, whatever the outcome.

### 2. Which correction for the number of attempts

A search tries many related strategies. The verdict uses the deflated Sharpe ratio with the raw number of attempts. The alternatives are the same ratio with an estimate of the number of independent attempts, and a bootstrap that compares the chosen strategy with the luckiest of all attempts.

- They are compared on returns with a known truth (20 or 150 attempts, correlated by 0, 0.5, or 0.9), and on all the markets above.
- **Rule for changing.** The verdict switches to another correction only if that correction, on its own, approves in fewer than 5% of markets without a pattern in every honest family (upper end of the 95% range), and also finds more of the planted patterns. If more than one qualifies, the one that finds most is used. Otherwise the raw number stays.

### 3. Real markets that Edge had never seen

Thirteen currencies from 1973 to 1998, from the Federal Reserve ([source and changes](../data/fx73/PROVENANCE.md)). Nothing in Edge was built or tuned with them. Published studies found that trend rules made money on these currencies in the 1970s and 1980s, and that this faded in the 1990s (Sweeney 1986, Levich and Thomas 1993, LeBaron 1999, Neely, Weller, and Ulrich 2009).

Three runs, with a trading cost of 0.05%:

1. **One rule from the literature**, written down in advance: hold each currency while it is above its 150-day average, sell it short while it is below. Equal weights, weekly, at 10% volatility.
2. **A search** over 2,000 strategies with seed 2026, the settings of the search on the landing page.
3. **The same currencies with their days in random order**, 200 times, with a search over 150 strategies each.

What we expect:

- The rule passes the check for luck. If the literature is right that the effect faded, it does worse in the locked years, which start in late 1993. We make no prediction about the verdict.
- The search picks a strategy that passes the check for luck.
- On shuffled days, Edge approves in fewer than 5% of markets.

### 4. A second backtester

`crates/edge/tests/oracle/backtest.py` is a separate backtester in Python. It shares no code with the engine, works in 40-digit decimals, and follows a written list of 17 rules. Both must agree on every case to within one part in a billion.
