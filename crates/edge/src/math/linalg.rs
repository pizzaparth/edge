//! Dense linear algebra on row-major matrices.

use super::fp::{hypot, sq};

#[derive(Clone, Debug, PartialEq)]
pub struct Matrix {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatrixError {
    NotPositiveDefinite,
    /// The column with this number, counted from one, is a combination of earlier ones.
    DependentColumn(usize),
    TooFewRows,
}

impl std::fmt::Display for MatrixError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::NotPositiveDefinite => write!(f, "The matrix is not positive definite."),
            Self::DependentColumn(c) => write!(f, "Column {c} depends on the other columns."),
            Self::TooFewRows => write!(f, "There are fewer observations than coefficients."),
        }
    }
}

impl std::error::Error for MatrixError {}

impl std::ops::Index<(usize, usize)> for Matrix {
    type Output = f64;
    fn index(&self, (r, c): (usize, usize)) -> &f64 {
        &self.data[r * self.cols + c]
    }
}

impl std::ops::IndexMut<(usize, usize)> for Matrix {
    fn index_mut(&mut self, (r, c): (usize, usize)) -> &mut f64 {
        &mut self.data[r * self.cols + c]
    }
}

pub fn dot(x: &[f64], y: &[f64]) -> f64 {
    x.iter().zip(y).fold(0.0, |s, (a, b)| s + a * b)
}

impl Matrix {
    pub fn zeros(rows: usize, cols: usize) -> Matrix {
        Matrix { rows, cols, data: vec![0.0; rows * cols] }
    }

    pub fn identity(n: usize) -> Matrix {
        Matrix::from_fn(n, n, |i, j| f64::from(u8::from(i == j)))
    }

    pub fn from_fn(rows: usize, cols: usize, f: impl Fn(usize, usize) -> f64) -> Matrix {
        let data = (0..rows * cols).map(|i| f(i / cols, i % cols)).collect();
        Matrix { rows, cols, data }
    }

    pub fn from_columns(columns: &[&[f64]]) -> Matrix {
        Matrix::from_fn(columns[0].len(), columns.len(), |i, j| columns[j][i])
    }

    pub fn row(&self, r: usize) -> &[f64] {
        &self.data[r * self.cols..(r + 1) * self.cols]
    }

    pub fn transpose(&self) -> Matrix {
        Matrix::from_fn(self.cols, self.rows, |i, j| self[(j, i)])
    }

    pub fn times(&self, other: &Matrix) -> Matrix {
        assert_eq!(self.cols, other.rows, "matrix sizes do not match");
        let mut out = Matrix::zeros(self.rows, other.cols);
        for i in 0..self.rows {
            for k in 0..self.cols {
                let v = self[(i, k)];
                for j in 0..other.cols {
                    out[(i, j)] += v * other[(k, j)];
                }
            }
        }
        out
    }

    pub fn apply(&self, x: &[f64]) -> Vec<f64> {
        (0..self.rows).map(|i| dot(self.row(i), x)).collect()
    }

    /// Lower Cholesky factor.
    pub fn cholesky(&self) -> Result<Matrix, MatrixError> {
        let n = self.rows;
        let mut l = Matrix::zeros(n, n);
        for j in 0..n {
            for i in j..n {
                let s = (0..j).fold(self[(i, j)], |s, k| s - l[(i, k)] * l[(j, k)]);
                if i == j {
                    if s.is_nan() || s <= 0.0 {
                        return Err(MatrixError::NotPositiveDefinite);
                    }
                    l[(i, i)] = s.sqrt();
                } else {
                    l[(i, j)] = s / l[(j, j)];
                }
            }
        }
        Ok(l)
    }

    /// Solve for a symmetric positive definite matrix.
    pub fn solve(&self, b: &[f64]) -> Result<Vec<f64>, MatrixError> {
        Ok(back_substitute(&self.cholesky()?, b))
    }

    /// Inverse of a symmetric positive definite matrix.
    pub fn inverse(&self) -> Result<Matrix, MatrixError> {
        let l = self.cholesky()?;
        let n = self.rows;
        let mut out = Matrix::zeros(n, n);
        for j in 0..n {
            let mut e = vec![0.0; n];
            e[j] = 1.0;
            for (i, v) in back_substitute(&l, &e).into_iter().enumerate() {
                out[(i, j)] = v;
            }
        }
        Ok(out)
    }
}

fn back_substitute(l: &Matrix, b: &[f64]) -> Vec<f64> {
    let n = l.rows;
    let mut x = b.to_vec();
    for i in 0..n {
        x[i] = (0..i).fold(x[i], |s, k| s - l[(i, k)] * x[k]) / l[(i, i)];
    }
    for i in (0..n).rev() {
        x[i] = (i + 1..n).fold(x[i], |s, k| s - l[(k, i)] * x[k]) / l[(i, i)];
    }
    x
}

/// Inverse of a lower triangular matrix.
pub fn lower_inverse(l: &Matrix) -> Matrix {
    let n = l.rows;
    let mut out = Matrix::zeros(n, n);
    for c in 0..n {
        for i in c..n {
            let one = f64::from(u8::from(i == c));
            out[(i, c)] = (c..i).fold(one, |s, j| s - l[(i, j)] * out[(j, c)]) / l[(i, i)];
        }
    }
    out
}

/// Least squares by Householder QR. Returns the coefficients and the inverse of X'X.
pub fn least_squares(x: &Matrix, y: &[f64]) -> Result<(Vec<f64>, Matrix), MatrixError> {
    let (m, n) = (x.rows, x.cols);
    if m < n {
        return Err(MatrixError::TooFewRows);
    }
    let mut a = x.clone();
    let mut b = y.to_vec();
    let mut diagonal = vec![0.0; n];
    for k in 0..n {
        let mut norm = (k..m).fold(0.0, |s, i| hypot(s, a[(i, k)]));
        let scale = (0..m).fold(0.0, |s, i| hypot(s, x[(i, k)]));
        if norm.is_nan() || norm <= 1e-11 * scale {
            return Err(MatrixError::DependentColumn(k + 1));
        }
        if a[(k, k)] < 0.0 {
            norm = -norm;
        }
        for i in k..m {
            a[(i, k)] /= norm;
        }
        a[(k, k)] += 1.0;
        for j in k + 1..n {
            let s = (k..m).fold(0.0, |s, i| s + a[(i, k)] * a[(i, j)]) / -a[(k, k)];
            for i in k..m {
                let v = a[(i, k)];
                a[(i, j)] += s * v;
            }
        }
        let s = (k..m).fold(0.0, |s, i| s + a[(i, k)] * b[i]) / -a[(k, k)];
        for i in k..m {
            b[i] += s * a[(i, k)];
        }
        diagonal[k] = -norm;
    }
    let mut beta = vec![0.0; n];
    for k in (0..n).rev() {
        beta[k] = (k + 1..n).fold(b[k], |s, j| s - a[(k, j)] * beta[j]) / diagonal[k];
    }
    let mut r = Matrix::zeros(n, n);
    for c in 0..n {
        for k in (0..=c).rev() {
            let one = f64::from(u8::from(k == c));
            r[(k, c)] = (k + 1..=c).fold(one, |s, j| s - a[(k, j)] * r[(j, c)]) / diagonal[k];
        }
    }
    Ok((beta, r.times(&r.transpose())))
}

/// Eigenvalues, largest first, and unit eigenvectors of a symmetric matrix, by cyclic Jacobi. The
/// largest entry of each vector is positive.
pub fn eigen(input: &Matrix) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = input.rows;
    let mut a = input.clone();
    let mut v = Matrix::identity(n);
    for _ in 0..100 {
        let total = a.data.iter().fold(0.0, |s, x| s + x * x);
        let off = (0..n * n).filter(|i| i % (n + 1) != 0).fold(0.0, |s, i| s + sq(a.data[i]));
        if off <= 1e-30 * total {
            break;
        }
        for p in 0..n.saturating_sub(1) {
            for q in p + 1..n {
                let apq = a[(p, q)];
                if apq == 0.0 {
                    continue;
                }
                let theta = (a[(q, q)] - a[(p, p)]) / (2.0 * apq);
                let sign = if theta >= 0.0 { 1.0 } else { -1.0 };
                let t = sign / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (kp, kq) = (a[(k, p)], a[(k, q)]);
                    a[(k, p)] = c * kp - s * kq;
                    a[(k, q)] = s * kp + c * kq;
                }
                for k in 0..n {
                    let (pk, qk) = (a[(p, k)], a[(q, k)]);
                    a[(p, k)] = c * pk - s * qk;
                    a[(q, k)] = s * pk + c * qk;
                    let (vp, vq) = (v[(k, p)], v[(k, q)]);
                    v[(k, p)] = c * vp - s * vq;
                    v[(k, q)] = s * vp + c * vq;
                }
            }
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| a[(j, j)].total_cmp(&a[(i, i)]));
    let vectors = order
        .iter()
        .map(|&i| {
            let column: Vec<f64> = (0..n).map(|k| v[(k, i)]).collect();
            let largest =
                column.iter().fold(0.0, |m, x| if x.abs() > f64::abs(m) { *x } else { m });
            if largest < 0.0 { column.iter().map(|x| -x).collect() } else { column }
        })
        .collect();
    (order.iter().map(|&i| a[(i, i)]).collect(), vectors)
}
