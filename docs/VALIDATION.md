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

## Results

`make bench` writes these numbers to `bench/results`. The commit that fixed the protocol is `474aad6`.

### 1. False alarms

| Markets | Standard test, nothing to find | Edge, nothing to find | Edge finds 0.03 | Edge finds 0.06 |
|---|---|---|---|---|
| Independent normal returns | 52.9% | 0% (0% to 0.4%) | 52.5% (45.6% to 59.3%) | 98% (95% to 99.2%) |
| Heavy tails | 54.8% | 0% (0% to 0.4%) | 48.5% (41.7% to 55.4%) | 96.5% (93% to 98.3%) |
| Volatility clustering | 54.9% | 0% (0% to 0.4%) | 52.5% (45.6% to 59.3%) | 96.5% (93% to 98.3%) |
| Autocorrelated prices | 61.5% | 0% (0% to 0.4%) | 51.5% (44.6% to 58.3%) | 98% (95% to 99.2%) |
| One dominant factor | 55.5% | 0% (0% to 0.4%) | 45% (38.3% to 51.9%) | 89.5% (84.5% to 93%) |
| Regime changes | 53.4% | 0% (0% to 0.4%) | 49.5% (42.6% to 56.4%) | 98% (95% to 99.2%) |
| Missing data | 61.1% | 0% (0% to 0.4%) | 47.5% (40.7% to 54.4%) | 96.5% (93% to 98.3%) |
| Shuffled real markets | 64.1% | 0% (0% to 0.4%) | 7.5% (4.6% to 12%) | 47% (40.2% to 53.9%) |
| All of these at once | 65.4% | 0.1% (0% to 0.6%) | 34% (27.8% to 40.8%) | 64% (57.1% to 70.3%) |
| Only survivors listed | 58.9% | 0% (0% to 0.4%) | 0% (0% to 1.9%) | 0% (0% to 1.9%) |

Ranges are 95%. 0.03 and 0.06 are the strengths of the planted pattern.

- **The claim holds in all nine honest families.** The highest upper end is 0.56%. In 9,000 markets with nothing to find, the standard test approved 5,236 strategies and Edge 1.
- **Edge is far stricter than 5%.** That has a price. With a pattern of strength 0.03 it misses about half, and on shuffled real markets, where only twenty assets carry the pattern, it misses more than nine in ten.
- **The expectation about survivors was wrong.** Without its rule against such lists, Edge would have approved 0 of 1,000 markets without a pattern, and 47.5% and 99.5% of those with one. The bias in this family was too small to fool it. The rule stays, because real lists can be worse and the prices cannot show it, but this study gives no evidence that it was needed.
- **Repeating the choice at earlier dates changed little here.** It prevented no false alarm, because the other checks left none to prevent, and it cost 12 of 3,600 detections. Planted patterns do not fade. Real ones do, and that is what this check is for.

### 2. Which correction

The checks for luck on their own, over the nine honest families:

| Correction, on its own | Worst family, nothing to find (upper end of range) | Families above 5% | Planted patterns found |
|---|---|---|---|
| No correction | 65.4% (68.3%) | 9 of 9 | 3,480 of 3,600 |
| Raw number of attempts | 0.5% (1.2%) | 0 of 9 | 2,483 of 3,600 |
| Estimated independent attempts | 0.5% (1.2%) | 0 of 9 | 2,490 of 3,600 |
| Bootstrap, chosen strategy | 6.3% (8%) | 7 of 9 | 2,934 of 3,600 |
| Bootstrap, best strategy | 10.3% (12.3%) | 9 of 9 | 3,088 of 3,600 |

On returns with a known truth. The first number in each cell is false approvals, which should stay below 5%. The second is how often real skill is recognised.

| Attempts | Correlation | Raw number | Independent | Bootstrap |
|---|---|---|---|---|
| 20 | 0.0 | 0.3% / 64% | 0.3% / 64% | 7.6% / 87% |
| 20 | 0.5 | 0.1% / 63% | 0.8% / 74% | 5.1% / 91% |
| 20 | 0.9 | 0.1% / 64% | 2.4% / 92% | 4.1% / 96% |
| 150 | 0.0 | 0.3% / 31% | 0.3% / 31% | 9.4% / 73% |
| 150 | 0.5 | 0% / 31% | 0% / 40% | 5.8% / 78% |
| 150 | 0.9 | 0% / 33% | 0.2% / 67% | 4.6% / 94% |

- **The bootstrap fails the rule.** It approves too much in most families, most of all when the attempts are unrelated and the history is short.
- **The estimate of independent attempts passes, and finds slightly more** than the raw number. By the rule above, the verdict switched to it. The gain is small in a real search, whose attempts are not alike enough, and large when attempts are nearly copies.
- After the switch all studies ran again with the same seeds. The tables show that run.

What the estimate assumes: every pair of attempts is related to the same degree, which is the average one. Attempts that form a few tight groups break this assumption. Attempts from earlier experiments leave only their number, so they always count in full.

### 3. Currencies, 1973 to 1998

| | 150-day rule | Best of 2,000 |
|---|---|---|
| Sharpe, 1973 to 1979 | 1.36 | 1.52 |
| Sharpe, 1980 to 1989 | 0.98 | 1.23 |
| Sharpe, 1990 to 1998 | 0.39 | 0.47 |
| Before 1993-11-10 | 0.98 | 1.28 |
| Locked years | 0.40 | 0.10 |
| Verdict | Survives | Inconclusive |

- **As expected, the rule passes the check for luck and does worse in the locked years.** Edge lets it survive. The decline from decade to decade is the one that the literature describes.
- **As expected, the search passes the check for luck.** Edge still answers "inconclusive", because its choice earned almost nothing in the locked years. A plain significance test would have approved it.
- **On shuffled days Edge approved 0% (0% to 1.9%)** of 200 markets, and the standard test 19%.

Before the protocol was committed, the data was only checked for damage: dates, gaps, and one-day jumps, and one week of prices around a typing error. No strategy had been run on it.

This is one dataset, and the literature was known when the rule was chosen. It shows that the referee can say yes to something real. It does not show that the rule can make money today.

### 4. The second backtester

It found five errors in the engine: a missing opening price emptied the account, a split on a day without a price doubled it, a dividend on such a day paid twice, a dividend inside a gap was lost, and market impact used a volume inflated by dividends. All were fixed before the studies ran. The two programs now agree on 26 fixed cases and 60 random markets.

## What is still open

- Nobody outside the project has repeated this. [REPLICATION.md](REPLICATION.md) makes it easy to.
- The families were chosen by the author of the referee. A family that someone else designs would be better evidence.
- The simulated searches try 150 strategies on 40 assets. Larger searches were only checked on real data.
