/** A plain summary of how complete and trustworthy a dataset is. */
import type { Issue } from './build.ts';
import { matchCalendar } from './calendar.ts';
import { fromDay, type Panel, series } from './panel.ts';

export interface QualityReport {
  from: string;
  to: string;
  days: number;
  calendar: string;
  missingSessions: number;
  assets: {
    symbol: string;
    name: string;
    class: string;
    first: string;
    last: string;
    coverage: number;
    delisted: boolean;
  }[];
  issues: Issue[];
  survivorship: { delisted: number; warning: string | null };
  notes: string[];
}

export function inspect(panel: Panel, issues: Issue[] = []): QualityReport {
  const match = matchCalendar(panel.days);
  const delisted = panel.assets.filter((a) => a.delisted !== undefined).length;
  const years = (panel.days.at(-1)! - panel.days[0]!) / 365.25;
  const equities = panel.assets.filter((a) => a.class === 'equity' || a.class === 'other').length;
  const suspicious = !delisted && equities >= 10 && years >= 5;
  return {
    from: fromDay(panel.days[0]!),
    to: fromDay(panel.days.at(-1)!),
    days: panel.days.length,
    calendar: match.calendar,
    missingSessions: match.missing.length,
    assets: panel.assets.map((asset, a) => {
      const close = series(panel, a);
      let first = -1;
      let last = -1;
      let have = 0;
      for (let d = 0; d < close.length; d++) {
        if (close[d] !== close[d]) continue;
        if (first < 0) first = d;
        last = d;
        have++;
      }
      return {
        symbol: asset.symbol,
        name: asset.name,
        class: asset.class,
        first: first < 0 ? '' : fromDay(panel.days[first]!),
        last: last < 0 ? '' : fromDay(panel.days[last]!),
        coverage: have / close.length,
        delisted: asset.delisted !== undefined,
      };
    }),
    issues,
    survivorship: {
      delisted,
      warning: suspicious
        ? `None of these ${equities} assets stopped trading in ${Math.round(years)} years. Failed companies are probably missing, which makes results look better than they were.`
        : null,
    },
    notes: panel.notes,
  };
}
