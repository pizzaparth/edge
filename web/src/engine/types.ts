/** Shapes of the answers that the Rust engine gives. The engine does all calculations. */

export type AssetClass = 'equity' | 'fx' | 'rates' | 'commodity' | 'crypto' | 'other';
export type PlantedSignal = 'none' | 'momentum' | 'reversal';

export interface Simulation {
  seed: number;
  assets: number;
  years: number;
  signal: PlantedSignal;
  strength: number;
}

export type Origin =
  { kind: 'macro' } | { kind: 'simulated'; options: Simulation } | { kind: 'import'; name: string };

export interface Quality {
  from: string;
  to: string;
  days: number;
  calendar: 'nyse' | 'weekdays' | 'always';
  missingSessions: number;
  assets: {
    symbol: string;
    name: string;
    class: AssetClass;
    first: string;
    last: string;
    coverage: number;
    delisted: boolean;
  }[];
  issues: { asset: string; kind: string; count: number }[];
  delisted: number;
  survivorship: string | null;
  notes: string[];
}

export interface DatasetInfo {
  name: string;
  hash: string;
  /** Name of the market, which stays the same when days are added. */
  market: string;
  days: number[];
  /** Index of the first locked day. */
  locked: number;
  columns: string[];
  quality: Quality;
  issueText: string[];
}

export interface Metrics {
  days: number;
  total: number;
  growth: number;
  volatility: number;
  sharpe: number;
  sortino: number;
  maxDrawdown: number;
  underwater: number;
  calmar: number;
  skew: number;
  kurtosis: number;
  hitRate: number;
  best: number;
  worst: number;
  var95: number;
  es95: number;
  t: number;
}

export interface Diagnostic {
  severity: 'error' | 'warning';
  message: string;
  hint: string | null;
  start: number;
  end: number;
  line: number;
  column: number;
}

export interface WasmStats {
  bytes: number;
  loops: number;
  fused: number;
  arrays: number;
}

export interface Compiled {
  name: string;
  hypothesis: string;
  words: string;
  assumptions: string[];
  listing: string[];
  written: number;
  operations: number;
  warmup: number;
  wasm: WasmStats;
}

export interface Spec {
  weights: 'proportional' | 'rank' | 'equal';
  neutral: boolean;
  longOnly: boolean;
  volatility: number | null;
  leverage: number;
  maxWeight: number;
  rebalance: 'daily' | 'weekly' | 'monthly';
  cost: number;
  impact: number;
  borrow: number;
  maxDrawdown: number | null;
}

export interface SearchOptions {
  budget: number;
  population: number;
  seed: number;
  families: string[];
  spec: Spec;
  maxSize: number;
}

export interface Trial {
  id: number;
  signal: string;
  family: string;
  parents: number[];
  generation: number;
  size: number;
  train: number;
  validation: number;
  sharpe: number;
  turnover: number;
}

export type Status = 'pass' | 'warn' | 'fail' | 'skip';
export type Verdict = 'survives' | 'inconclusive' | 'rejected';

export interface Check {
  id: string;
  title: string;
  question: string;
  status: Status;
  finding: string;
  core: boolean;
}

export interface Slice {
  name: string;
  days: number;
  sharpe: number;
  profit: number;
}

export interface Rolling {
  folds: { from: string; to: string; chosen: string; train: number; test: number }[];
  /** Was a whole search repeated, or only the choice of settings? */
  searched: boolean;
  sharpe: number;
  confidence: number;
}

export interface Build {
  source: string;
  commit: string | null;
  compiler: string;
  target: string;
  profile: string;
  features: string;
}

/** One line in the log of everything that was tried. */
export interface Entry {
  id: string;
  created: string;
  kind: 'search' | 'test' | 'started';
  market: string;
  dataset: string;
  name: string;
  tried: string;
  attempts: number;
  opened: string | null;
}

/** What was done to a market before. */
export interface Past {
  attempts: number;
  opened: string[];
  tried: Record<string, number>;
}

export interface Outcome {
  verdict: Verdict;
  summary: string;
  checks: Check[];
  trials: number;
  range: { start: number; locked: number; end: number };
  from: string;
  locked: string;
  to: string;
  research: Metrics;
  later: Metrics;
  deflated: { probability: number; hurdle: number; observed: number; independent?: number };
  overfit: { probability: number; loss: number; slope: number; points: [number, number][] } | null;
  ability: { statistic: number; p: number; chosen: number | null } | null;
  /** The choice repeated at earlier dates. Missing in older experiments. */
  rolling?: Rolling | null;
  /** Strategies that have been shown the locked years, with this one. */
  openings?: number;
  regimes: { conditions: Slice[]; periods: Slice[] };
  neighbours: { change: string; sharpe: number }[];
  timing: { p: number; typical: number } | null;
  exposure: {
    alpha: number;
    alphaT: number;
    r2: number;
    betas: { name: string; beta: number; t: number }[];
  } | null;
  costs: { multiple: number; sharpe: number }[];
  returns: number[];
  days: number[];
  trades: number;
  costsPaid: number;
  profit: [string, number][];
}

export interface Experiment {
  schema: 1 | 2;
  id: string;
  created: string;
  engine: string;
  build?: Build | null;
  name: string;
  dataset: {
    origin: Origin;
    name: string;
    hash: string;
    market?: string;
    assets: number;
    notes: string[];
    columns: [string, 'price' | 'volume' | 'number'][];
  };
  source: string;
  seed: number;
  attempts: number;
  earlier: number;
  search: { options: SearchOptions; discarded: number; trials: Trial[]; chosen: number } | null;
  result: Outcome;
  resultHash: string;
}

export interface Bands {
  paths: number;
  sharpeLow: number;
  sharpeHigh: number;
  drawdownTypical: number;
  drawdownBad: number;
  loss: number;
  step: number;
  bands: [number[], number[], number[], number[], number[]];
}

export interface Histogram {
  edges: number[];
  counts: number[];
}

export interface SeriesView {
  days: number[];
  equity: number[];
  drawdown: number[];
  rolling: (number | null)[];
  yearly: [number, number][];
  histogram: Histogram;
  monteCarlo: Bands;
}

export interface SearchStep {
  more: boolean;
  /** Repeats of the search at earlier dates: finished, and all of them. */
  again: [number, number] | null;
  done: number;
  budget: number;
  generation: number;
  best: number | null;
  fresh: Trial[];
}

export interface AssetView {
  days: number[];
  prices: (number | null)[];
  volatility: number[];
  calm: number;
  regimes: { volatilities: [number, number]; stay: [number, number] };
  histogram: Histogram;
  autocorrelation: number[];
  mean: number;
  deviation: number;
  skew: number;
  kurtosis: number;
  unitRoot: { statistic: number; p: number; lags: number; critical: [number, number, number] };
  kpss: { statistic: number; p: number };
  hurst: number;
  clustering: number;
  garch: { alpha: number; beta: number; longRun: number };
  diffusion: { drift: number; volatility: number; jumpShare: number };
  tail: { threshold: number; shape: number; scale: number; share: number } | null;
  tailRisk: [number, number] | null;
  normalRisk: number;
}

export interface PairRow {
  a: string;
  b: string;
  hedge: number;
  p: number;
  adjusted: number;
  halfLife: number | null;
  correlation: number;
}

export interface PairView {
  zscore: (number | null)[];
  equity: number[];
  metrics: Metrics;
  copulas: { family: string; parameter: number; df: number; aic: number; lowerTail: number }[];
}

export interface FeatureRow {
  key: string;
  name: string;
  rank: number;
  information: number;
  p: number;
  adjusted: number;
  nonlinear: boolean;
}

export interface LeadRow {
  leader: string;
  follower: string;
  correlation: number;
  p: number;
  adjusted: number;
}

export interface FactorView {
  components: { explained: number[]; loadings: number[][] };
  symbols: string[];
  premiums: { name: string; premium: number; t: number }[];
}

export interface FormulaRow {
  expression: string;
  size: number;
  train: number;
  test: number;
}

export interface WalkView {
  folds: { from: number; to: number; chosen: string; train: number; test: number }[];
  variants: number;
  metrics: Metrics;
}

export interface AllocationView {
  names: string[];
  days: number[];
  methods: {
    key: string;
    name: string;
    metrics: Metrics;
    equity: number[];
    weights: number[];
  }[];
  frontier: { mean: number; volatility: number }[];
  single: [number, number][];
  shrinkage: number;
  correlation: number[][];
  equalRisk: number[];
  parityRisk: number[];
}

export interface Language {
  functions: { name: string; usage: string; help: string; group: 'time' | 'assets' | 'math' }[];
  settings: { name: string; usage: string; choices: string[]; help: string }[];
  classes: string[];
  families: { key: string; name: string; why: string }[];
}

export interface Preview {
  days: number[];
  equity: number[];
  /** Calendar day on which the locked period starts. */
  locked: number;
  research: Metrics;
  /** The score that luck alone would reach after this many attempts, and the score to beat it. */
  luck: { probability: number; hurdle: number; observed: number };
  milliseconds: number;
}

export interface Race {
  values: number;
  same: number;
  interpreter: number;
  compiled: number;
  wasm: WasmStats;
}
