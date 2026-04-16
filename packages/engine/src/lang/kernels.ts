/** Numbers that name the operations of the Rust core. They must match `ffi.rs` and `point.rs`. */
import type { CrossOp, PointOp, WindowOp } from './ir.ts';

export const KERNELS: Record<WindowOp | CrossOp, number> = {
  ts_mean: 0,
  ts_std: 1,
  ts_sum: 2,
  ts_min: 3,
  ts_max: 4,
  ts_rank: 5,
  ts_median: 6,
  ts_ema: 7,
  ts_slope: 8,
  ts_corr: 9,
  ts_beta: 10,
  cs_mean: 11,
  cs_std: 12,
  cs_rank: 13,
};

export const POINTS: Record<Exclude<PointOp, 'const' | 'field' | 'lag'>, number> = {
  add: 0,
  sub: 1,
  mul: 2,
  div: 3,
  pow: 4,
  min: 5,
  max: 6,
  neg: 7,
  abs: 8,
  sqrt: 9,
  log: 10,
  exp: 11,
  tanh: 12,
  sign: 13,
  lt: 14,
  le: 15,
  eq: 16,
  ne: 17,
  and: 18,
  or: 19,
  not: 20,
  if: 21,
};
