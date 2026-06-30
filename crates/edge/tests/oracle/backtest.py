"""A second backtester, used only to check the first one.

It shares no code with the engine, and nothing but this list of rules. It works in 40-digit
decimal arithmetic, walks one day at a time, and is written to be read rather than to be fast.
It needs only the Python standard library.

    python3 backtest.py            write cases.json
    python3 backtest.py --check    fail if cases.json is not what this script produces

Prices
  1. A price that is zero or negative counts as missing. A day with a close but no open opens at
     its close.
  2. A missing day repeats the last close for at most five days of data. After that there is no
     price until a real one returns.
  3. A split or dividend takes effect before the open of its day. A repeated price is divided by
     the split and reduced by the dividend.

Each day, in this order
  4. Short positions pay the yearly borrowing rate divided by 252, on yesterday's value.
  5. Splits multiply shares. Dividends pay holders and charge short sellers.
  6. If there are opening prices: value everything at the open, fill orders at the open, then value
     at the close. If not: value at the close, then fill at the close.
  7. If the account is below its peak by more than the drawdown limit, sell everything and ignore
     the signal for 63 days. The peak then starts again from the current value.
  8. On a rebalance day, turn the signal into target weights. They replace all waiting orders.

Orders
  9. An order can only fill on a day with a real price, and never on the day it was made.
 10. All orders of a day are sized against the account value before any of them fills.
 11. An asset that stopped trading is sold on the next day at its last price.
 12. Cost is a fixed share of the value traded, plus impact * volatility * sqrt(size / money).
     `volatility` is the root mean square daily total return, and `money` the average close times
     volume, over the 20 days before the trade. `size` treats the account as one million dollars.
     The ratio is at most 1, and it is 1 when nothing was traded.

Targets
 13. An asset counts if it has a signal and a price. The others get a weight of zero.
 14. Rank weights run evenly from -1 to 1, with ties sharing their average. Equal weights keep the
     sign. Neutral subtracts the average. Long only removes negative weights, after that.
 15. Weights are scaled so that their absolute values add up to the leverage limit.
 16. With a volatility target, they are scaled again so that the same weights over the last 63 days
     would have had that yearly volatility. There is no target before 63 days of returns.
 17. Then each weight is capped, and all of them shrink if they exceed the leverage limit.
"""

import json
import random
import sys
from datetime import date, timedelta
from decimal import Decimal as D
from decimal import getcontext
from pathlib import Path

getcontext().prec = 40
CAPITAL = D(1_000_000)
FILE = Path(__file__).with_name("cases.json")


def quotes(asset, days, has_open):
    """Open, close, volume, whether the price is real, and the total return, for each day."""
    rows = {r[0]: r for r in asset["rows"]}
    last_day = asset["delisted"]
    out, close, age = [], None, 0
    for i, day in enumerate(days):
        ratio, cash = D(1), D(0)
        for kind, value in actions_on(asset, days, i):
            if kind == "split":
                ratio, cash = ratio * value, cash / value
            else:
                cash += value
        # What yesterday's price is worth in today's shares, without today's dividend.
        carried = None if close is None else close / ratio - cash
        row = rows.get(day)
        price = D(str(row[2])) if row and row[2] is not None else None
        if price is not None and price <= 0:
            price = None
        if price is not None:
            opening = D(str(row[1])) if has_open and row[1] is not None else None
            if opening is None or opening <= 0:
                opening = price
            volume = D(str(row[3])) if row[3] is not None else D(0)
            move = price / carried - 1 if carried is not None and age <= 5 else D(0)
            out.append(dict(open=opening, close=price, volume=volume, real=True, move=move))
            close, age = price, 0
            continue
        age += 1
        close = carried
        quoted = close if age <= 5 and (last_day is None or day <= last_day) else None
        out.append(dict(open=quoted, close=quoted, volume=D(0), real=False, move=D(0)))
    return out


def actions_on(asset, days, i):
    """An action on a day without data moves to the next day of data."""
    before = days[i - 1] if i else -(10**9)
    return [(k, D(str(v))) for day, k, v in asset["actions"] if before < day <= days[i]]


def rebalances(days, rule):
    epoch = date(1970, 1, 1)
    key = {
        "daily": lambda t: t,
        "weekly": lambda t: t.isocalendar()[:2],
        "monthly": lambda t: (t.year, t.month),
    }[rule]
    keys = [key(epoch + timedelta(days=d)) for d in days]
    return [i == 0 or keys[i] != keys[i - 1] for i in range(len(days))]


def shape(values, spec):
    """Rules 13 to 15. `values` holds None for assets that do not count."""
    known = [v for v in values if v is not None]
    if spec["weights"] == "equal":
        values = [None if v is None else D((v > 0) - (v < 0)) for v in values]
    elif spec["weights"] == "rank":

        def place(v):
            if len(known) == 1:
                return D(0)
            below = sum(o < v for o in known)
            level = sum(o == v for o in known)
            return (2 * D(below) + level - 1) / (len(known) - 1) - 1

        values = [None if v is None else place(v) for v in values]
    if spec["neutral"]:
        average = sum(v for v in values if v is not None) / len(known)
        values = [None if v is None else v - average for v in values]
    weights = [D(0) if v is None or (spec["longOnly"] and v < 0) else v for v in values]
    gross = sum(abs(w) for w in weights)
    return [w / gross * D(str(spec["leverage"])) for w in weights] if gross else weights


def aim(d, signal, q, spec):
    """Target weights for the day, or None if there can be no target yet."""
    values = [
        D(str(s[d])) if s[d] is not None and a[d]["close"] is not None else None
        for s, a in zip(signal, q)
    ]
    if all(v is None for v in values):
        return None
    weights = shape(values, spec)
    if spec["volatility"] is not None:
        if d < 63:
            return None
        path = [sum(w * a[i]["move"] for w, a in zip(weights, q)) for i in range(d - 62, d + 1)]
        mean = sum(path) / 63
        risk = (sum((p - mean) ** 2 for p in path) / 63 * 252).sqrt()
        scale = D(str(spec["volatility"])) / risk if risk else D(0)
        weights = [w * scale for w in weights]
    cap, limit = D(str(spec["maxWeight"])), D(str(spec["leverage"]))
    weights = [max(-cap, min(cap, w)) for w in weights]
    gross = sum(abs(w) for w in weights)
    return [w * limit / gross for w in weights] if gross > limit else weights


def cost_share(d, asset, size, spec):
    share = D(str(spec["cost"]))
    if spec["impact"]:
        past = asset[max(0, d - 20) : d]
        volatility = (sum(p["move"] ** 2 for p in past) / len(past)).sqrt()
        money = sum((p["close"] or D(0)) * p["volume"] for p in past) / len(past)
        part = min(D(1), size / money) if money else D(1)
        share += D(str(spec["impact"])) * volatility * part.sqrt()
    return share


def run(case):
    spec, assets = case["spec"], case["assets"]
    has_open = case["open"]
    days = sorted({r[0] for a in assets for r in a["rows"]})
    q = [quotes(a, days, has_open) for a in assets]
    turn = rebalances(days, spec["rebalance"])
    n = len(assets)
    cash, shares, price = CAPITAL, [D(0)] * n, [None] * n
    orders = [None] * n
    ever, peak, resume = False, CAPITAL, 0
    paid = dict(costs=D(0), dividends=D(0), borrowing=D(0))
    equity, trades = [], []

    def value(a):
        return shares[a] * price[a] if shares[a] else D(0)

    def worth():
        return cash + sum(value(a) for a in range(n))

    for d, day in enumerate(days):
        for a in range(n):
            if value(a) < 0:
                fee = -value(a) * D(str(spec["borrow"])) / 252
                cash -= fee
                paid["borrowing"] += fee
        for a in range(n):
            for kind, amount in actions_on(assets[a], days, d):
                if kind == "split":
                    shares[a] *= amount
                    price[a] = price[a] / amount if price[a] is not None else None
                else:
                    cash += shares[a] * amount
                    paid["dividends"] += shares[a] * amount
                    price[a] = price[a] - amount if price[a] is not None else None

        def mark(field):
            for a in range(n):
                if q[a][d][field] is not None:
                    price[a] = q[a][d][field]

        def fill():
            nonlocal cash
            base = worth()
            for a in range(n):
                ended = assets[a]["delisted"]
                gone = ended is not None and day > ended
                if gone:
                    weight = D(0)
                elif orders[a] is not None and q[a][d]["real"]:
                    weight = orders[a]
                else:
                    continue
                orders[a] = None
                change = weight * base - value(a)
                if change == 0:
                    continue
                count = -shares[a] if weight == 0 else change / price[a]
                cost = abs(change) * cost_share(d, q[a], abs(change) / base * CAPITAL, spec)
                shares[a] += count
                cash -= count * price[a] + cost
                paid["costs"] += cost
                trades.append([d, a, float(count), float(price[a]), float(cost)])

        mark("open" if has_open else "close")
        fill()
        if has_open:
            mark("close")
        now = worth()
        if now <= 0:
            equity += [0.0] * (len(days) - d)
            break
        equity.append(float(now / CAPITAL))
        if spec["maxDrawdown"] is not None:
            peak = max(peak, now)
            if d >= resume and now < peak * (1 - D(str(spec["maxDrawdown"]))):
                resume, peak = d + 63, now
                orders = [D(0)] * n
                continue
            if d < resume:
                peak = now
                continue
        if turn[d]:
            weights = aim(d, case["signal"], q, spec)
            if weights is None:
                # No signal at all means no position, but only once there has been one.
                orders = [D(0)] * n if ever else orders
            else:
                orders = weights
                ever = ever or any(weights)
    return dict(equity=equity, trades=trades, **{k: float(v) for k, v in paid.items()})


PLAIN = dict(
    weights="proportional", neutral=False, longOnly=False, volatility=None, leverage=1.0,
    maxWeight=1.0, rebalance="daily", cost=0.0, impact=0.0, borrow=0.0, maxDrawdown=None,
)  # fmt: skip
START = 18_000


def asset(closes, opens=None, volume=1_000_000, actions=(), delisted=None):
    """One asset from lists of prices. None is a missing day."""
    rows = [
        [START + i, opens[i] if opens else None, c, volume]
        for i, c in enumerate(closes)
        if c is not None
    ]
    return dict(
        rows=rows,
        actions=[[START + d, k, v] for d, k, v in actions],
        delisted=None if delisted is None else START + delisted,
    )


def fixed():
    """One small case for each rule that is easy to get wrong."""

    def case(name, assets, signal=None, opens=False, **spec):
        count = len({r[0] for a in assets for r in a["rows"]})
        signal = signal or [[1.0] * count for _ in assets]
        return dict(name=name, open=opens, assets=assets, signal=signal, spec={**PLAIN, **spec})

    flat = asset([50.0] * 12)
    yield case("buys on the day after the signal", [asset([10, 11, 12, 13])])
    yield case("fills at the open", [asset([10, 12, 13, 15], [10, 11, 14, 13])], opens=True)
    yield case("a missing open fills at the close",
               [asset([10, 12, 13, 15], [10, None, 14, 13])], opens=True)
    yield case("a split", [asset([100, 100, 51, 52, 53], actions=[(2, "split", 2)])])
    yield case("a reverse split", [asset([2, 2, 21, 20, 22], actions=[(2, "split", 0.1)])])
    yield case("a split while short", [asset([100, 100, 51, 52, 53], actions=[(2, "split", 2)])],
               signal=[[-1.0] * 5])
    yield case("a dividend", [asset([100, 100, 97, 98, 99], actions=[(2, "dividend", 3)])])
    yield case("a dividend while short",
               [asset([100, 100, 97, 98, 99], actions=[(2, "dividend", 3)])],
               signal=[[-1.0] * 5])
    yield case("a split and a dividend on one day",
               [asset([100, 100, 48, 49, 50], actions=[(2, "split", 2), (2, "dividend", 1.5)])],
               impact=0.5)
    yield case("a dividend and a split on one day",
               [asset([100, 100, 48, 49, 50], actions=[(2, "dividend", 3), (2, "split", 2)])],
               impact=0.5)
    # The second asset only provides days on which the first has no price.
    yield case("a split on a day without a price",
               [asset([100, 100, 100, None, 52, 53, 54], actions=[(3, "split", 2)]),
                asset([50.0] * 7)])
    yield case("a dividend on a day without a price",
               [asset([100, 100, 100, None, 97, 98, 99], actions=[(3, "dividend", 3)]),
                asset([50.0] * 7)])
    yield case("a split inside a long gap",
               [asset([100, 100, 100] + [None] * 8 + [52, 53], actions=[(9, "split", 2)]),
                asset([50.0] * 13)])
    yield case("a dividend inside a long gap",
               [asset([100, 100, 100] + [None] * 8 + [97, 98], actions=[(9, "dividend", 3)]),
                asset([50.0] * 13)], impact=0.5)
    yield case("an action on a weekend",
               [asset([100, 100, None, None, 52, 53], actions=[(2, "split", 2)])])
    yield case("orders wait for a real price",
               [asset([20, None, None, 23, 24, 25]), asset([50.0] * 6)])
    yield case("no order fills on a price that is too old",
               [asset([20, 21] + [None] * 7 + [30, 31, 32]), flat], cost=0.001)
    yield case("an asset stops trading",
               [asset([10, 11, 9, 4], delisted=3), asset([50.0] * 8)], cost=0.001)
    yield case("a short position in an asset that stops trading",
               [asset([10, 11, 9, 4], delisted=3), asset([50.0] * 8)],
               signal=[[-1.0] * 8, [1.0] * 8], cost=0.001, borrow=0.05)
    yield case("borrowing costs", [asset([100, 100, 90, 95, 105, 100])],
               signal=[[-1.0] * 6], borrow=0.1)
    yield case("fixed costs", [asset([100, 104, 98, 101, 103]), asset([50, 49, 52, 51, 50])],
               signal=[[1.0, -1.0, 1.0, -1.0, 1.0], [1.0] * 5], cost=0.01)
    yield case("market impact",
               [asset([100, 104, 98, 101, 103], volume=5000), asset([50, 49, 52, 51, 50])],
               signal=[[1.0, -1.0, 1.0, -1.0, 1.0], [1.0] * 5], impact=1.0)
    yield case("market impact after a dividend",
               [asset([100, 104, 60, 61, 63], volume=5000, actions=[(2, "dividend", 40)])],
               signal=[[1.0, 1.0, -1.0, 1.0, -1.0]], impact=1.0)
    yield case("an account that loses everything", [asset([1, 1, 1, 3, 3])], signal=[[-1.0] * 5])
    yield case("the drawdown limit", [asset([100, 100, 104, 90, 91, 95, 99])], maxDrawdown=0.1)
    yield case("the signal disappears", [asset([10, 11, 12, 13, 14, 15])],
               signal=[[1.0, 1.0, None, None, 1.0, 1.0]])


def mixed(rng, i):
    """A random market with everything at once, traded under random settings."""
    n, t = rng.randint(1, 5), rng.choice([30, 45, 60, 110])
    has_open = rng.random() < 0.6
    # Real calendars have weekends.
    days = [START + k for k in range(t * 7 // 5 + 7) if (START + k + 3) % 7 < 5][:t]
    assets = []
    for a in range(n):
        price, rows, actions = rng.uniform(5, 200), [], []
        # The first asset is always there, so that every day exists.
        whole = a == 0
        begins = 0 if whole or rng.random() < 0.7 else rng.randrange(t // 2)
        ends = t - 1 if whole or rng.random() < 0.7 else rng.randrange(t // 2, t - 1)
        away = 0
        for d in range(begins, ends + 1):
            price = max(0.5, price * (1 + rng.gauss(0, 0.03)))
            if d > begins and rng.random() < 0.04:
                ratio = rng.choice([2, 3, 0.5, 1.5])
                actions.append([days[d], "split", ratio])
                price /= ratio
            if d > begins and rng.random() < 0.05:
                cash = round(price * rng.uniform(0.005, 0.05), 2)
                if cash:
                    actions.append([days[d], "dividend", cash])
                    price -= cash
            if not whole and away == 0 and d > begins and rng.random() < 0.05:
                away = rng.choice([1, 2, 5, 6, 9])
            if away and d < ends:
                away -= 1
                continue
            opening = None
            if has_open and rng.random() > 0.02:
                opening = round(price * (1 + rng.gauss(0, 0.01)), 3)
            volume = None if rng.random() < 0.02 else rng.randrange(1000, 200_000)
            rows.append([days[d], opening, round(price, 3), volume])
        assets.append(dict(rows=rows, actions=actions, delisted=days[ends] if ends < t - 1 else None))
    sign = [
        [None if rng.random() < 0.05 else round(rng.gauss(0, 1), 2) for _ in days] for _ in assets
    ]
    spec = dict(
        weights=rng.choice(["proportional", "rank", "equal"]),
        neutral=rng.random() < 0.4,
        longOnly=rng.random() < 0.3,
        volatility=0.15 if t == 110 and rng.random() < 0.7 else None,
        leverage=rng.choice([0.5, 1.0, 2.0]),
        maxWeight=rng.choice([0.2, 0.5, 1.0]),
        rebalance=rng.choice(["daily", "weekly", "monthly"]),
        cost=rng.choice([0.0, 0.0005, 0.002]),
        impact=rng.choice([0.0, 0.5, 1.0]),
        borrow=rng.choice([0.0, 0.01, 0.1]),
        maxDrawdown=rng.choice([None, None, 0.05, 0.15]),
    )
    return dict(name=f"random market {i}", open=has_open, assets=assets, signal=sign, spec=spec)


def main():
    rng = random.Random(20260611)
    cases = [*fixed(), *(mixed(rng, i) for i in range(60))]
    text = json.dumps([{**c, "expected": run(c)} for c in cases], separators=(",", ":")) + "\n"
    if "--check" in sys.argv:
        same = FILE.read_text(encoding="utf-8") == text
        print(f"{len(cases)} cases, {'unchanged' if same else 'CHANGED'}")
        sys.exit(not same)
    FILE.write_text(text, encoding="utf-8", newline="\n")
    print(f"Wrote {len(cases)} cases, {len(text):,} bytes")


if __name__ == "__main__":
    main()
