/** Strategies to start from in the lab. The first three are the ideas of the playground. */
import { IDEAS } from '../landing/ideas.ts';

const ideas = IDEAS.map((i) => ({
  name: i.name,
  source: i.program(Object.fromEntries(i.dials.map((d) => [d.key, d.start]))),
}));

export const PRESETS: { name: string; source: string }[] = [
  ...ideas,
  {
    name: 'Same month last year',
    source: `strategy "Same month last year"
because "Harvests, heating, and tax dates repeat."

signal returns(lag(close, 231), 21)
       / std(returns(close), 42)

portfolio {
  volatility 10%
  cost 2bps
}
`,
  },
  {
    name: 'Cheat',
    source: `strategy "Tomorrow's newspaper"
because "Knowing the future helps."

signal lag(close, -1) / close - 1
`,
  },
];
