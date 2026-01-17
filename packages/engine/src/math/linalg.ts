/** Dense linear algebra on row-major matrices. */

export interface Matrix {
  rows: number;
  cols: number;
  data: Float64Array;
}

export function matrix(rows: number, cols: number, data?: ArrayLike<number>): Matrix {
  return { rows, cols, data: data ? Float64Array.from(data) : new Float64Array(rows * cols) };
}

export function fromRows(rows: ArrayLike<number>[]): Matrix {
  const m = matrix(rows.length, rows[0]?.length ?? 0);
  rows.forEach((r, i) => {
    for (let j = 0; j < m.cols; j++) m.data[i * m.cols + j] = r[j]!;
  });
  return m;
}

export function fromColumns(columns: ArrayLike<number>[]): Matrix {
  const m = matrix(columns[0]?.length ?? 0, columns.length);
  columns.forEach((c, j) => {
    for (let i = 0; i < m.rows; i++) m.data[i * m.cols + j] = c[i]!;
  });
  return m;
}

export function identity(n: number): Matrix {
  const m = matrix(n, n);
  for (let i = 0; i < n; i++) m.data[i * n + i] = 1;
  return m;
}

export function toRows(m: Matrix): number[][] {
  return Array.from({ length: m.rows }, (_, i) =>
    Array.from(m.data.subarray(i * m.cols, (i + 1) * m.cols)),
  );
}

export function transpose(a: Matrix): Matrix {
  const out = matrix(a.cols, a.rows);
  for (let i = 0; i < a.rows; i++) {
    for (let j = 0; j < a.cols; j++) out.data[j * a.rows + i] = a.data[i * a.cols + j]!;
  }
  return out;
}

export function multiply(a: Matrix, b: Matrix): Matrix {
  if (a.cols !== b.rows) throw new Error(`cannot multiply ${a.cols} columns by ${b.rows} rows`);
  const out = matrix(a.rows, b.cols);
  for (let i = 0; i < a.rows; i++) {
    for (let k = 0; k < a.cols; k++) {
      const v = a.data[i * a.cols + k]!;
      if (v === 0) continue;
      for (let j = 0; j < b.cols; j++) {
        out.data[i * b.cols + j]! += v * b.data[k * b.cols + j]!;
      }
    }
  }
  return out;
}

export function matVec(a: Matrix, x: ArrayLike<number>): Float64Array {
  const out = new Float64Array(a.rows);
  for (let i = 0; i < a.rows; i++) {
    let s = 0;
    for (let j = 0; j < a.cols; j++) s += a.data[i * a.cols + j]! * x[j]!;
    out[i] = s;
  }
  return out;
}

export function dot(x: ArrayLike<number>, y: ArrayLike<number>): number {
  let s = 0;
  for (let i = 0; i < x.length; i++) s += x[i]! * y[i]!;
  return s;
}

/** Lower Cholesky factor. Throws if the matrix is not positive definite. */
export function cholesky(a: Matrix): Matrix {
  const n = a.rows;
  const l = matrix(n, n);
  for (let j = 0; j < n; j++) {
    for (let i = j; i < n; i++) {
      let s = a.data[i * n + j]!;
      for (let k = 0; k < j; k++) s -= l.data[i * n + k]! * l.data[j * n + k]!;
      if (i === j) {
        if (!(s > 0)) throw new Error('matrix is not positive definite');
        l.data[i * n + i] = Math.sqrt(s);
      } else {
        l.data[i * n + j] = s / l.data[j * n + j]!;
      }
    }
  }
  return l;
}

/** Solve a x = b for a symmetric positive definite matrix. */
export function solveSpd(a: Matrix, b: ArrayLike<number>): Float64Array {
  const n = a.rows;
  const l = cholesky(a).data;
  const x = Float64Array.from(b);
  for (let i = 0; i < n; i++) {
    for (let k = 0; k < i; k++) x[i]! -= l[i * n + k]! * x[k]!;
    x[i]! /= l[i * n + i]!;
  }
  for (let i = n - 1; i >= 0; i--) {
    for (let k = i + 1; k < n; k++) x[i]! -= l[k * n + i]! * x[k]!;
    x[i]! /= l[i * n + i]!;
  }
  return x;
}

export function inverseSpd(a: Matrix): Matrix {
  const n = a.rows;
  const out = matrix(n, n);
  for (let j = 0; j < n; j++) {
    const e = new Float64Array(n);
    e[j] = 1;
    const x = solveSpd(a, e);
    for (let i = 0; i < n; i++) out.data[i * n + j] = x[i]!;
  }
  return out;
}

/**
 * Least squares by Householder QR. Returns the coefficients and (X'X)^-1.
 * Throws when a column is a combination of the others.
 */
export function leastSquares(
  x: Matrix,
  y: ArrayLike<number>,
): { beta: Float64Array; xtxInverse: Matrix } {
  const { rows: m, cols: n } = x;
  if (m < n) throw new Error('fewer observations than coefficients');
  const a = Float64Array.from(x.data);
  const b = Float64Array.from(y);
  const diag = new Float64Array(n);
  for (let k = 0; k < n; k++) {
    let norm = 0;
    for (let i = k; i < m; i++) norm = Math.hypot(norm, a[i * n + k]!);
    let scale = 0;
    for (let i = 0; i < m; i++) scale = Math.hypot(scale, x.data[i * n + k]!);
    if (!(norm > 1e-11 * scale)) throw new Error(`column ${k + 1} depends on the other columns`);
    if (a[k * n + k]! < 0) norm = -norm;
    for (let i = k; i < m; i++) a[i * n + k]! /= norm;
    a[k * n + k]! += 1;
    for (let j = k + 1; j <= n; j++) {
      let s = 0;
      for (let i = k; i < m; i++) s += a[i * n + k]! * (j < n ? a[i * n + j]! : b[i]!);
      s = -s / a[k * n + k]!;
      for (let i = k; i < m; i++) {
        if (j < n) a[i * n + j]! += s * a[i * n + k]!;
        else b[i]! += s * a[i * n + k]!;
      }
    }
    diag[k] = -norm;
  }
  const beta = new Float64Array(n);
  for (let k = n - 1; k >= 0; k--) {
    let s = b[k]!;
    for (let j = k + 1; j < n; j++) s -= a[k * n + j]! * beta[j]!;
    beta[k] = s / diag[k]!;
  }
  const rInverse = matrix(n, n);
  for (let c = 0; c < n; c++) {
    for (let k = c; k >= 0; k--) {
      let s = k === c ? 1 : 0;
      for (let j = k + 1; j <= c; j++) s -= a[k * n + j]! * rInverse.data[j * n + c]!;
      rInverse.data[k * n + c] = s / diag[k]!;
    }
  }
  return { beta, xtxInverse: multiply(rInverse, transpose(rInverse)) };
}

/** Eigenvalues (largest first) and unit eigenvectors of a symmetric matrix, by cyclic Jacobi. */
export function eigenSymmetric(input: Matrix): { values: Float64Array; vectors: Float64Array[] } {
  const n = input.rows;
  const a = Float64Array.from(input.data);
  const v = identity(n).data;
  for (let sweep = 0; sweep < 100; sweep++) {
    let off = 0;
    let total = 0;
    for (let i = 0; i < n; i++) {
      for (let j = 0; j < n; j++) {
        total += a[i * n + j]! ** 2;
        if (i !== j) off += a[i * n + j]! ** 2;
      }
    }
    if (off <= 1e-30 * total) break;
    for (let p = 0; p < n - 1; p++) {
      for (let q = p + 1; q < n; q++) {
        const apq = a[p * n + q]!;
        if (apq === 0) continue;
        const theta = (a[q * n + q]! - a[p * n + p]!) / (2 * apq);
        const t = (theta >= 0 ? 1 : -1) / (Math.abs(theta) + Math.sqrt(theta * theta + 1));
        const c = 1 / Math.sqrt(t * t + 1);
        const s = t * c;
        for (let k = 0; k < n; k++) {
          const kp = a[k * n + p]!;
          const kq = a[k * n + q]!;
          a[k * n + p] = c * kp - s * kq;
          a[k * n + q] = s * kp + c * kq;
        }
        for (let k = 0; k < n; k++) {
          const pk = a[p * n + k]!;
          const qk = a[q * n + k]!;
          a[p * n + k] = c * pk - s * qk;
          a[q * n + k] = s * pk + c * qk;
          const vp = v[k * n + p]!;
          const vq = v[k * n + q]!;
          v[k * n + p] = c * vp - s * vq;
          v[k * n + q] = s * vp + c * vq;
        }
      }
    }
  }
  const order = Array.from({ length: n }, (_, i) => i).sort(
    (i, j) => a[j * n + j]! - a[i * n + i]!,
  );
  return {
    values: Float64Array.from(order, (i) => a[i * n + i]!),
    vectors: order.map((i) => {
      const vec = Float64Array.from({ length: n }, (_, k) => v[k * n + i]!);
      let big = 0;
      for (const e of vec) if (Math.abs(e) > Math.abs(big)) big = e;
      return big < 0 ? vec.map((e) => -e) : vec;
    }),
  };
}
