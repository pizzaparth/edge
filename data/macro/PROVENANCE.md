# Macro dataset

`macro.csv` holds daily values from 1999-01-04 to 2026-12-24. The files were downloaded on 2026-12-24 and merged with `scripts/build_macro.py`.

| Columns                               | Source                                            | Address                                                                                                            | Terms                                  |
| ------------------------------------- | ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | -------------------------------------- |
| `EURUSD` and the other currencies     | European Central Bank, euro reference rates       | https://www.ecb.europa.eu/stats/eurofxref/eurofxref-hist.zip                                                       | Free to reuse when the source is cited |
| `WTI`, `BRENT`, `GASOLINE`, `HEATING` | US Energy Information Administration, spot prices | https://www.eia.gov/dnav/pet/hist_xls/ (`RWTCd`, `RBRTEd`, `EER_EPMRU_PF4_Y35NY_DPGd`, `EER_EPD2F_PF4_Y35NY_DPGd`) | Public domain                          |
| `Y3M`, `Y2`, `Y5`, `Y10`, `Y20`       | Federal Reserve Board, release H.15               | https://www.federalreserve.gov/datadownload/                                                                       | Public domain                          |

SHA-256 of `macro.csv`: `8b7f015fafba38db9f79e740e0cb6f95180fdb35891f86554b8c52533e0cc05c`

## What was changed

- The ECB publishes units of each currency per euro. The file stores US dollars per unit of currency, computed from the same day's rates.
- Values are rounded to six significant digits.
- Days with fewer than five values were dropped.

## Known problems

- The EIA series have many missing days before 2006. The engine marks repeated prices and does not trade on them.
- WTI closed at -36.98 dollars on 2020-04-20. The value is kept in the file. The engine treats it as missing, because a return from a negative price has no meaning.
- Natural gas spot prices were left out on purpose. They are for next-day delivery, and their spikes reverse in ways nobody can trade.
- The ECB records its rates in the early afternoon in Frankfurt, and the US markets close hours later.
