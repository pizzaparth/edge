# Currencies, 1973 to 1998

`fx73.csv` holds the daily value in US dollars of one unit of thirteen currencies, from 1973-04-02 to 1998-12-31. It ends before the macro dataset begins, so the two share no day.

| | |
|---|---|
| Source | Federal Reserve Board, release H.10, noon buying rates in New York |
| Address | https://www.federalreserve.gov/releases/h10/hist/ (`dat89_xx.htm` and `dat96_xx.htm`) |
| Downloaded | 2026-12-24 |
| Terms | Public domain |
| Script | `scripts/build_fx73.py` |

`sources.sha256` holds the fingerprint of each downloaded page.

## What was changed

- Rates quoted as units for one dollar were inverted. Values are rounded to six significant digits.
- A value is dropped if it moves by more than 3% and is back within 1.2% on the next day. This removes sixteen values. Most are typing errors at the source, such as the Danish krone on 1985-05-14.

## Known problems

- Returns are spot moves and leave out interest, which was large for some of these currencies.
- Most European currencies were tied to the mark, so thirteen currencies are far fewer independent markets.
- The list holds currencies that the Federal Reserve chose to publish. Currencies that collapsed are missing.
