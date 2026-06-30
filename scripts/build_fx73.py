"""Build data/fx73/fx73.csv from the pages of the Federal Reserve's release H.10.

Usage: python -I scripts/build_fx73.py FOLDER

FOLDER holds the pages dat89_xx.htm and dat96_xx.htm, saved as xx_89.htm and xx_96.htm, from
https://www.federalreserve.gov/releases/h10/hist/
"""

import csv
import hashlib
import html
import re
import sys
from datetime import datetime
from pathlib import Path

OUT = Path(__file__).resolve().parents[1] / "data" / "fx73"
CODES = {
    "ge": "DEM", "ja": "JPY", "uk": "GBP", "sz": "CHF", "fr": "FRF", "it": "ITL", "ne": "NLG",
    "be": "BEF", "ca": "CAD", "al": "AUD", "sd": "SEK", "no": "NOK", "dn": "DKK",
}  # fmt: skip
# Published as US dollars for one unit. The others are units for one US dollar.
PER_UNIT = {"GBP", "AUD"}
# Most currencies floated from March 1973. The macro dataset starts in January 1999.
FIRST, LAST = "1973-04-02", "1998-12-31"


def read(path):
    """Unit of the series, and its values by date."""
    text = html.unescape(re.sub(r"<[^>]+>", " ", path.read_text(encoding="latin-1")))
    unit = re.search(r"SPOT EXCHANGE RATE,\s*(\S+)", text, re.IGNORECASE).group(1)
    rows = re.findall(r"(\d{1,2})-\s*([A-Za-z]{3})-\s*(\d{2})\s+(\d+\.\d+|ND)\b", text)
    out = {}
    for day, month, year, value in rows:
        if value != "ND":
            century = 19 if int(year) > 70 else 20
            date = datetime.strptime(f"{day} {month} {century}{year}", "%d %b %Y")
            out[date.strftime("%Y-%m-%d")] = float(value)
    return unit, out


def drop_spikes(values):
    """Remove values that move by over 3% and are back within 1.2% of the start on the next day.

    Most are typing errors at the source, such as the Danish krone on 1985-05-14, which left its
    fixed band with the mark for one day. A strategy could seem to profit from them.
    """
    days = sorted(values)
    bad = [
        b
        for a, b, c in zip(days, days[1:], days[2:])
        if abs(values[b] / values[a] - 1) > 0.03 and abs(values[c] / values[a] - 1) < 0.012
    ]
    return {d: v for d, v in values.items() if d not in bad}, bad


def main():
    folder = Path(sys.argv[1])
    series, hashes = {}, []
    for code, symbol in CODES.items():
        values = {}
        for part in ("89", "96"):
            path = folder / f"{code}_{part}.htm"
            hashes.append(f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}")
            unit, found = read(path)
            # The file stores US dollars for one unit of currency.
            flip = symbol not in PER_UNIT
            values |= {d: 1 / v if flip else v for d, v in found.items()}
            print(f"{symbol} {path.name}: {unit}, {len(found)} days{', inverted' if flip else ''}")
        series[symbol], bad = drop_spikes({d: values[d] for d in values if FIRST <= d <= LAST})
        print(f"{symbol} dropped: {', '.join(bad) or 'none'}")
    days = sorted({d for v in series.values() for d in v})
    OUT.mkdir(parents=True, exist_ok=True)
    with (OUT / "fx73.csv").open("w", newline="", encoding="utf-8") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(["date", *series])
        for d in days:
            w.writerow([d, *(f"{v[d]:.6g}" if d in v else "" for v in series.values())])
    (OUT / "sources.sha256").write_text("\n".join(hashes) + "\n", encoding="utf-8")
    data = (OUT / "fx73.csv").read_bytes()
    print(f"{len(days)} days, {len(data):,} bytes, sha256 {hashlib.sha256(data).hexdigest()}")


if __name__ == "__main__":
    main()
