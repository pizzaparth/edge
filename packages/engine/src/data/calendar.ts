/** Trading calendars, computed from rules so that no data file is needed. */
import { toDay, weekday, yearOf } from './panel.ts';

export type CalendarName = 'nyse' | 'weekdays' | 'always';

const pad = (n: number) => String(n).padStart(2, '0');
const date = (y: number, m: number, d: number) => toDay(`${y}-${pad(m)}-${pad(d)}`);

/** The nth given weekday of a month, or the last one when n is -1. */
function nth(year: number, month: number, day: number, n: number): number {
  if (n > 0) {
    const first = date(year, month, 1);
    return first + ((day - weekday(first) + 7) % 7) + 7 * (n - 1);
  }
  const last = (month === 12 ? date(year + 1, 1, 1) : date(year, month + 1, 1)) - 1;
  return last - ((weekday(last) - day + 7) % 7);
}

/** Easter Sunday, by the anonymous Gregorian algorithm. */
export function easter(year: number): number {
  const a = year % 19;
  const b = Math.floor(year / 100);
  const c = year % 100;
  const h =
    (19 * a + b - Math.floor(b / 4) - Math.floor((b - Math.floor((b + 8) / 25) + 1) / 3) + 15) % 30;
  const l = (32 + 2 * (b % 4) + 2 * Math.floor(c / 4) - h - (c % 4)) % 7;
  const m = Math.floor((a + 11 * h + 22 * l) / 451);
  const month = Math.floor((h + l - 7 * m + 114) / 31);
  return date(year, month, ((h + l - 7 * m + 114) % 31) + 1);
}

/** Closures that no rule predicts. */
const SPECIAL = [
  '2001-09-11',
  '2001-09-12',
  '2001-09-13',
  '2001-09-14',
  '2004-06-11',
  '2007-01-02',
  '2012-10-29',
  '2012-10-30',
  '2018-12-05',
  '2025-01-09',
].map(toDay);

/** Full-day New York Stock Exchange holidays, valid from 1998. */
export function nyseHolidays(year: number): number[] {
  const observed = (day: number) =>
    weekday(day) === 6 ? day - 1 : weekday(day) === 0 ? day + 1 : day;
  const newYear = date(year, 1, 1);
  const days = [
    nth(year, 1, 1, 3),
    nth(year, 2, 1, 3),
    easter(year) - 2,
    nth(year, 5, 1, -1),
    observed(date(year, 7, 4)),
    nth(year, 9, 1, 1),
    nth(year, 11, 4, 4),
    observed(date(year, 12, 25)),
    ...SPECIAL.filter((d) => yearOf(d) === year),
  ];
  // The exchange does not move a Saturday New Year's Day back into December.
  if (weekday(newYear) !== 6) days.push(observed(newYear));
  if (year >= 2022) days.push(observed(date(year, 6, 19)));
  return days.sort((a, b) => a - b);
}

export function sessions(calendar: CalendarName, from: number, to: number): Int32Array {
  const closed = new Set<number>();
  if (calendar === 'nyse') {
    for (let y = yearOf(from); y <= yearOf(to); y++) for (const d of nyseHolidays(y)) closed.add(d);
  }
  const out: number[] = [];
  for (let d = from; d <= to; d++) {
    const w = weekday(d);
    if (calendar !== 'always' && (w === 0 || w === 6)) continue;
    if (!closed.has(d)) out.push(d);
  }
  return Int32Array.from(out);
}

/** Guess the calendar a set of days follows, and list where the two disagree. */
export function matchCalendar(days: Int32Array): {
  calendar: CalendarName;
  missing: number[];
  unexpected: number[];
} {
  const from = days[0]!;
  const to = days[days.length - 1]!;
  const have = new Set(days);
  const weekends = days.reduce((n, d) => n + (weekday(d) % 6 === 0 ? 1 : 0), 0);
  const options: CalendarName[] = weekends > days.length * 0.1 ? ['always'] : ['nyse', 'weekdays'];
  return options
    .map((calendar) => {
      const expected = sessions(calendar, from, to);
      const set = new Set(expected);
      return {
        calendar,
        missing: Array.from(expected).filter((d) => !have.has(d)),
        unexpected: Array.from(days).filter((d) => !set.has(d)),
      };
    })
    .sort(
      (a, b) => a.missing.length + a.unexpected.length - b.missing.length - b.unexpected.length,
    )[0]!;
}
