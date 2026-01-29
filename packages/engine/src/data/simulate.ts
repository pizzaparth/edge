/** A made-up stock market. Because the truth is known, it can be used to test the referee. */
import { Random } from '../math/random.ts';
import { type AssetInput, type BuildResult, buildPanel } from './build.ts';
import { sessions } from './calendar.ts';
import { fromDay, toDay } from './panel.ts';

export type PlantedSignal = 'none' | 'momentum' | 'reversal';

export interface SimulationOptions {
  seed: number;
  assets?: number;
  years?: number;
  signal?: PlantedSignal;
  /**
   * Share of a stock's daily risk that the planted signal explains, as a correlation.
   * 0.01 is realistic for a good signal and 0.03 is very strong.
   */
  strength?: number;
}

const SECTORS = 6;

export function simulateEquities(options: SimulationOptions): BuildResult {
  const { seed, assets = 60, years = 10, signal = 'none', strength = 0 } = options;
  const rng = new Random(seed);
  const start = toDay('2010-01-04');
  const days = sessions('nyse', start, start + Math.round(years * 365.25));
  const t = days.length;

  const market = new Float64Array(t);
  const sectors = Array.from({ length: SECTORS }, () => new Float64Array(t));
  const level = new Float64Array(t);
  let h = 1;
  let shock = 0;
  for (let d = 0; d < t; d++) {
    h = 0.03 + 0.09 * shock * shock + 0.88 * h;
    shock = Math.sqrt(h) * rng.normal();
    level[d] = Math.sqrt(h);
    market[d] = 0.0003 + 0.0085 * shock;
    for (const s of sectors) s[d] = 0.004 * level[d]! * rng.normal();
  }

  const inputs: AssetInput[] = [];
  for (let a = 0; a < assets; a++) {
    const own = rng.fork();
    const sector = a % SECTORS;
    const beta = 0.6 + 0.8 * own.uniform();
    const risk = 0.009 + 0.012 * own.uniform();
    const yieldRate = own.chance(0.6) ? 0.01 + 0.03 * own.uniform() : 0;
    const turnover = 14 + 1.2 * own.normal();
    const observations: AssetInput['observations'] = [];
    const actions: NonNullable<AssetInput['actions']> = [];
    const returns = new Float64Array(t);
    let price = Math.exp(3.4 + 0.7 * own.normal());
    let delistedOn: number | undefined;
    let slow = 0;
    let fast = 0;
    for (let d = 0; d < t; d++) {
      const noise = (level[d]! ** 0.5 * risk * own.studentT(5)) / Math.sqrt(5 / 3);
      let edge = 0;
      if (d > 80 && signal === 'momentum') edge = (strength * risk * slow) / (risk * Math.sqrt(60));
      if (d > 80 && signal === 'reversal') edge = (-strength * risk * fast) / (risk * Math.sqrt(5));
      const own1 = edge + noise;
      const r = Math.max(-0.7, beta * market[d]! + sectors[sector]![d]! + own1);
      returns[d] = own1;
      slow += own1 - (d >= 60 ? returns[d - 60]! : 0);
      fast += own1 - (d >= 5 ? returns[d - 5]! : 0);

      const before = price;
      const overnight = 0.3 * r + 0.3 * risk * own.normal();
      let close = before * (1 + r);
      let open = before * (1 + overnight);
      const day = days[d]!;
      if (yieldRate && d % 63 === (a * 7) % 63 && d) {
        const cash = Math.round(before * yieldRate * 25) / 100;
        if (cash > 0) {
          actions.push({ day, kind: 'dividend', value: cash });
          close -= cash;
          open -= cash;
        }
      }
      if (before > 180) {
        const ratio = before > 400 ? 4 : 2;
        actions.push({ day, kind: 'split', value: ratio });
        close /= ratio;
        open /= ratio;
      }
      const reach = risk * Math.max(open, close) * 0.6;
      const high = Math.max(open, close) + Math.abs(own.normal()) * reach;
      const low = Math.min(open, close) - Math.abs(own.normal()) * reach;
      observations.push({
        day,
        values: {
          open,
          high,
          low: Math.max(low, 0.5 * Math.min(open, close)),
          close,
          volume: Math.round(
            Math.exp(turnover + 8 * Math.abs(r) + 0.3 * own.normal()) / Math.max(close, 1),
          ),
        },
      });
      price = close;
      // Weak companies fail. A dataset without them would flatter every strategy.
      if (d > 250 && (price < 2 || own.chance(price < 6 ? 0.0015 : 0.00003))) {
        delistedOn = day;
        break;
      }
    }
    inputs.push({
      symbol: `S${String(a + 1).padStart(2, '0')}`,
      name: `Simulated company ${a + 1}`,
      class: 'equity',
      observations,
      actions,
      ...(delistedOn !== undefined && { delistedOn }),
    });
  }
  const planted =
    signal === 'none' || !strength
      ? 'No signal was planted, so any strategy that looks good here is luck.'
      : `A ${signal} signal was planted with strength ${strength}.`;
  return buildPanel(inputs, {
    id: `sim-${seed}-${assets}-${years}-${signal}-${strength}`,
    name: 'Simulated stocks',
    source: 'simulated',
    minCoverage: 0,
    notes: [`These companies do not exist. The market starts on ${fromDay(start)}.`, planted],
  });
}
