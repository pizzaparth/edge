/** The ideas of the playground: each one is a sentence with numbers to drag, and its program. */

export interface Dial {
  key: string;
  /** What a screen reader says. */
  name: string;
  start: number;
  min: number;
  max: number;
  step: number;
}
export interface Idea {
  name: string;
  /** Text and dials, in reading order. A string that starts with @ is a dial. */
  sentence: string[];
  dials: Dial[];
  program: (v: Record<string, number>) => string;
}

const dial = (
  key: string,
  name: string,
  start: number,
  min: number,
  max: number,
  step = 1,
): Dial => ({
  key,
  name,
  start,
  min,
  max,
  step,
});

export const IDEAS: Idea[] = [
  {
    name: 'Follow the trend',
    sentence: [
      'Buy what rose over the last ',
      '@look',
      ' days and sell what fell. Hold less of whatever was wild in the last ',
      '@calm',
      ' days.',
    ],
    dials: [
      dial('look', 'Days to look back', 252, 20, 500, 4),
      dial('calm', 'Days used to measure risk', 63, 10, 250),
    ],
    program: (v) => `strategy "Follow the trend"
because "Investors react slowly to news, so moves continue."

let trend = close / lag(close, ${v.look}) - 1
let risk  = std(returns(close), ${v.calm})

signal trend / risk

portfolio {
  volatility 10%
  rebalance weekly
  cost 2bps
}
`,
  },
  {
    name: 'Buy the dip',
    sentence: [
      'Buy what fell far below its ',
      '@look',
      '-day average, and sell what rose far above it. Every trade costs ',
      '@cost',
      ' hundredths of a percent.',
    ],
    dials: [
      dial('look', 'Days in the average', 10, 3, 120),
      dial('cost', 'Cost of a trade', 2, 0, 20),
    ],
    program: (v) => `strategy "Buy the dip"
because "Sellers in a hurry push prices too far."

signal -zscore(close, ${v.look})

portfolio {
  volatility 10%
  rebalance daily
  cost ${v.cost}bps
}
`,
  },
  {
    name: 'Calm beats wild',
    sentence: [
      'Buy the calmest markets of the last ',
      '@look',
      ' days and sell the wildest. Aim for swings of ',
      '@risk',
      ' percent a year.',
    ],
    dials: [
      dial('look', 'Days to look back', 126, 10, 400, 2),
      dial('risk', 'Yearly swings in percent', 10, 2, 25),
    ],
    program: (v) => `strategy "Calm beats wild"
because "Few investors can borrow, so calm assets stay cheap."

signal 0.5 - rank(std(returns(close), ${v.look}))

portfolio {
  weights rank
  neutral yes
  volatility ${v.risk}%
  cost 2bps
}
`,
  },
];
