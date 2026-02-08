/** Every function in the language, with the help text shown in the editor. */

export interface FunctionInfo {
  name: string;
  usage: string;
  help: string;
  group: 'time' | 'assets' | 'math';
}

export const FUNCTIONS: FunctionInfo[] = [
  { name: 'lag', usage: 'lag(x, 5)', help: 'The value five days ago.', group: 'time' },
  { name: 'delta', usage: 'delta(x, 5)', help: 'The change over five days.', group: 'time' },
  {
    name: 'returns',
    usage: 'returns(x, 5)',
    help: 'The percentage change over five days. The default is one day.',
    group: 'time',
  },
  {
    name: 'mean',
    usage: 'mean(x, 20)',
    help: 'The average of the last 20 days. Without a window, the average across assets.',
    group: 'time',
  },
  {
    name: 'std',
    usage: 'std(x, 20)',
    help: 'The standard deviation of the last 20 days. Without a window, across assets.',
    group: 'time',
  },
  { name: 'sum', usage: 'sum(x, 20)', help: 'The total of the last 20 days.', group: 'time' },
  {
    name: 'ema',
    usage: 'ema(x, 20)',
    help: 'An average that gives recent days more weight.',
    group: 'time',
  },
  {
    name: 'median',
    usage: 'median(x, 20)',
    help: 'The middle value of the last 20 days.',
    group: 'time',
  },
  {
    name: 'highest',
    usage: 'highest(x, 20)',
    help: 'The largest value of the last 20 days.',
    group: 'time',
  },
  {
    name: 'lowest',
    usage: 'lowest(x, 20)',
    help: 'The smallest value of the last 20 days.',
    group: 'time',
  },
  {
    name: 'slope',
    usage: 'slope(x, 20)',
    help: 'The daily change of a straight line fitted to the last 20 days.',
    group: 'time',
  },
  {
    name: 'corr',
    usage: 'corr(x, y, 60)',
    help: 'The correlation of two series over 60 days.',
    group: 'time',
  },
  {
    name: 'beta',
    usage: 'beta(y, x, 60)',
    help: 'How much y moves when x moves by one, over 60 days.',
    group: 'time',
  },
  {
    name: 'rank',
    usage: 'rank(x)',
    help: 'Position among all assets today, from 0 to 1. With a window, position among recent days.',
    group: 'assets',
  },
  {
    name: 'zscore',
    usage: 'zscore(x)',
    help: 'Distance from the average asset, in standard deviations. With a window, distance from the recent average.',
    group: 'assets',
  },
  {
    name: 'demean',
    usage: 'demean(x)',
    help: 'The value minus the average across assets.',
    group: 'assets',
  },
  { name: 'abs', usage: 'abs(x)', help: 'The size without the sign.', group: 'math' },
  { name: 'sign', usage: 'sign(x)', help: 'Minus one, zero, or one.', group: 'math' },
  { name: 'log', usage: 'log(x)', help: 'The natural logarithm.', group: 'math' },
  { name: 'exp', usage: 'exp(x)', help: 'The exponential.', group: 'math' },
  { name: 'sqrt', usage: 'sqrt(x)', help: 'The square root.', group: 'math' },
  {
    name: 'tanh',
    usage: 'tanh(x)',
    help: 'Squeezes any number into the range from -1 to 1.',
    group: 'math',
  },
  { name: 'min', usage: 'min(x, y)', help: 'The smaller of two values.', group: 'math' },
  { name: 'max', usage: 'max(x, y)', help: 'The larger of two values.', group: 'math' },
  { name: 'clip', usage: 'clip(x, -3, 3)', help: 'Limits a value to a range.', group: 'math' },
  {
    name: 'if',
    usage: 'if(test, x, y)',
    help: 'x where the test is true, and y elsewhere.',
    group: 'math',
  },
];

export const FIELD_HELP: Record<string, string> = {
  open: 'First price of the day.',
  high: 'Highest price of the day.',
  low: 'Lowest price of the day.',
  close: 'Last price of the day, adjusted for splits and dividends.',
  volume: 'Shares traded, adjusted for splits.',
};
