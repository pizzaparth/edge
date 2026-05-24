/** Turns numbers and days into text. */

const DAY = 86_400_000;
export const date = (day: number) => new Date(day * DAY).toISOString().slice(0, 10);
export const month = (day: number) =>
  new Date(day * DAY).toLocaleDateString('en-GB', {
    month: 'short',
    year: 'numeric',
    timeZone: 'UTC',
  });
export const year = (day: number) => new Date(day * DAY).getUTCFullYear();

/** Fixed decimals, without a minus sign in front of zero. */
export function fixed(v: number | null | undefined, places = 2): string {
  if (v === null || v === undefined || !Number.isFinite(v)) return 'none';
  const text = v.toFixed(places);
  return (Number(text) === 0 ? text.replace('-', '') : text).replace('-', '\u2212');
}
export const percent = (v: number, places = 0) => `${fixed(v * 100, places)}%`;
export const whole = (v: number) => v.toLocaleString('en-US');
export const plural = (n: number, one: string, many = `${one}s`) =>
  `${whole(n)} ${n === 1 ? one : many}`;
export const probability = (p: number) => (p < 0.001 ? 'under 0.001' : p.toFixed(3));
