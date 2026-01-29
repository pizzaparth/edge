"""Build data/macro/macro.csv from the files published by each agency.

Usage: python scripts/build_macro.py DOWNLOAD_DIR

Needs xlrd, because the EIA publishes old-format Excel files. See
data/macro/PROVENANCE.md for the download addresses.
"""

import csv
import datetime as dt
import hashlib
import pathlib
import sys

import xlrd

START = "1999-01-04"
CURRENCIES = ["EUR", "JPY", "GBP", "CHF", "AUD", "CAD", "NZD", "SEK", "NOK", "ZAR", "SGD", "KRW"]
ENERGY = {
    "WTI": "RWTCd.xls",
    "BRENT": "RBRTEd.xls",
    "GASOLINE": "EER_EPMRU_PF4_Y35NY_DPGd.xls",
    "HEATING": "EER_EPD2F_PF4_Y35NY_DPGd.xls",
}
YIELDS = {
    "Y3M": "RIFLGFCM03_N.B",
    "Y2": "RIFLGFCY02_N.B",
    "Y5": "RIFLGFCY05_N.B",
    "Y10": "RIFLGFCY10_N.B",
    "Y20": "RIFLGFCY20_N.B",
}


def currencies(path):
    """ECB rates are units per euro. Return US dollars per unit instead."""
    out = {}
    with open(path) as f:
        for row in csv.DictReader(f):
            usd = float(row["USD"])
            day = {"EURUSD": usd}
            for code in CURRENCIES[1:]:
                if row[code] not in ("", "N/A"):
                    day[code + "USD"] = usd / float(row[code])
            out[row["Date"]] = day
    return out


def energy(folder):
    out = {}
    for name, file in ENERGY.items():
        sheet = xlrd.open_workbook(folder / file).sheet_by_index(1)
        for r in range(3, sheet.nrows):
            date, value = sheet.row_values(r)[:2]
            if value == "":
                continue
            iso = (dt.date(1899, 12, 30) + dt.timedelta(days=int(date))).isoformat()
            out.setdefault(iso, {})[name] = float(value)
    return out


def yields(path):
    out = {}
    with open(path) as f:
        rows = list(csv.reader(f))
    header = next(i for i, r in enumerate(rows) if r and r[0] == "Time Period")
    column = {name: rows[header].index(code) for name, code in YIELDS.items()}
    for row in rows[header + 1 :]:
        day = {n: float(row[c]) for n, c in column.items() if row[c] not in ("", "ND")}
        if day:
            out[row[0]] = day
    return out


def main():
    folder = pathlib.Path(sys.argv[1])
    merged = {}
    for source in (
        currencies(folder / "ecb" / "eurofxref-hist.csv"),
        energy(folder),
        yields(folder / "h15.csv"),
    ):
        for date, values in source.items():
            merged.setdefault(date, {}).update(values)
    columns = [c + "USD" for c in CURRENCIES] + list(ENERGY) + list(YIELDS)
    target = pathlib.Path(__file__).parent.parent / "data" / "macro" / "macro.csv"
    target.parent.mkdir(parents=True, exist_ok=True)
    with open(target, "w", newline="") as f:
        out = csv.writer(f, lineterminator="\n")
        out.writerow(["date", *columns])
        for date in sorted(d for d in merged if d >= START):
            row = [merged[date].get(c) for c in columns]
            if sum(v is not None for v in row) < 5:
                continue
            out.writerow([date, *("" if v is None else f"{v:.6g}" for v in row)])
    data = target.read_bytes()
    print(len(data.splitlines()) - 1, "days", len(data), "bytes", hashlib.sha256(data).hexdigest())


if __name__ == "__main__":
    main()
