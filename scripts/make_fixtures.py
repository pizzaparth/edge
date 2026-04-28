"""Write reference values for the engine tests.

Usage: python scripts/make_fixtures.py
Needs numpy, scipy, statsmodels, scikit-learn, and arch.
"""

import json
import pathlib
import warnings

import numpy as np
from arch import arch_model
from scipy import special, stats
from sklearn.covariance import LedoitWolf, ledoit_wolf
from sklearn.linear_model import ElasticNet, Lasso, Ridge
from statsmodels.api import OLS, add_constant
from statsmodels.stats.diagnostic import acorr_ljungbox
from statsmodels.stats.multitest import multipletests
from statsmodels.tsa.ar_model import AutoReg
from statsmodels.tsa.stattools import acf, adfuller, coint, kpss, pacf
from statsmodels.tsa.vector_ar.vecm import coint_johansen

warnings.filterwarnings("ignore")
rng = np.random.default_rng(20260101)
out = {}


def r(x):
    return np.round(np.asarray(x, dtype=float), 10).tolist()


def full(x):
    return np.asarray(x, dtype=float).tolist()


xs = [-8.0, -3.5, -1.0, -0.1, 0.0, 0.3, 1.96, 5.0]
ps = [1e-12, 1e-5, 0.01, 0.2, 0.5, 0.8, 0.999]
out["special"] = {
    "x": xs,
    "p": ps,
    "normalCdf": full(stats.norm.cdf(xs)),
    "normalInv": full(stats.norm.ppf(ps)),
    "studentCdf": full(stats.t.cdf(xs, 4.5)),
    "studentInv": full(stats.t.ppf(ps, 4.5)),
    "chi2Sf": full(stats.chi2.sf([0.5, 3, 20, 80], 7)),
    "fSf": full(stats.f.sf([0.5, 3, 20], 3, 40)),
    "logGamma": full(special.gammaln([0.1, 0.5, 3.3, 50])),
    "digamma": full(special.digamma([0.1, 0.5, 3.3, 50])),
}

n = 240
X = rng.normal(size=(n, 3))
X[:, 2] = 0.7 * X[:, 0] + 0.5 * X[:, 2]
e = np.zeros(n)
for t in range(1, n):
    e[t] = 0.5 * e[t - 1] + rng.standard_t(5)
X, e = np.array(r(X)), np.array(r(e))
y = np.array(r(1.0 + X @ np.array([0.8, 0.0, -0.4]) + 0.6 * e))
fit = OLS(y, add_constant(X)).fit()
nw = OLS(y, add_constant(X)).fit(cov_type="HAC", cov_kwds={"maxlags": 4, "use_correction": False})
en = ElasticNet(alpha=0.1, l1_ratio=0.5, tol=1e-14, max_iter=100000).fit(X, y)
la = Lasso(alpha=0.1, tol=1e-14, max_iter=100000).fit(X, y)
ri = Ridge(alpha=5.0).fit(X, y)
out["regression"] = {
    "x": [full(c) for c in X.T],
    "y": full(y),
    "beta": full(fit.params),
    "se": full(fit.bse),
    "p": full(fit.pvalues),
    "r2": fit.rsquared,
    "adjustedR2": fit.rsquared_adj,
    "f": fit.fvalue,
    "aic": fit.aic,
    "bic": fit.bic,
    "neweyWest": full(nw.bse),
    "elasticNet": [en.intercept_, *full(en.coef_)],
    "lasso": [la.intercept_, *full(la.coef_)],
    "ridge": [ri.intercept_, *full(ri.coef_)],
}

walk = np.array(r(np.cumsum(rng.normal(size=400))))
ar = np.zeros(400)
for t in range(1, 400):
    ar[t] = 0.85 * ar[t - 1] + rng.normal()
ar = np.array(r(ar))
pair = np.array(r(2 + 1.5 * walk + ar))
third = np.array(r(np.cumsum(rng.normal(size=400))))
lb = acorr_ljungbox(ar, lags=[10])
auto = AutoReg(ar, lags=2).fit()


def unit(res):
    return {"statistic": res[0], "p": res[1], "lags": int(res[2]), "critical": full(list(res[4].values()))}


eg = coint(pair, walk, autolag="aic")
eg0 = coint(pair, walk, maxlag=1, autolag=None)
jo = coint_johansen(np.column_stack([walk, pair, third]), 0, 1)
kp = kpss(walk, regression="c", nlags=10)
kp2 = kpss(ar, regression="c", nlags=10)
out["timeseries"] = {
    "walk": full(walk),
    "ar": full(ar),
    "pair": full(pair),
    "third": full(third),
    "acf": full(acf(ar, nlags=10)),
    "pacf": full(pacf(ar, nlags=10, method="ldbiased")),
    "ljungBox": [float(lb.lb_stat.iloc[0]), float(lb.lb_pvalue.iloc[0])],
    "ar2": full(auto.params),
    "adfWalk": unit(adfuller(walk)),
    "adfAr": unit(adfuller(ar)),
    "adfTrend": unit(adfuller(walk, regression="ct")),
    "kpss": [[kp[0], kp[1]], [kp2[0], kp2[1]]],
    "engleGranger": {"statistic": eg[0], "p": eg[1], "critical": full(eg[2])},
    "engleGrangerFixed": {"statistic": eg0[0], "p": eg0[1]},
    "johansen": {"trace": full(jo.lr1), "eigenvalues": full(jo.eig), "vector": full(jo.evec[:, 0] / jo.evec[0, 0])},
}

g = np.zeros(1500)
h = 1.0
for t in range(1500):
    if t:
        h = 0.05 + 0.08 * g[t - 1] ** 2 + 0.87 * h
    g[t] = np.sqrt(h) * rng.normal()
g = np.array(r(g))
gm = arch_model(g, mean="Constant", p=1, q=1).fit(disp="off", options={"ftol": 1e-12})
out["garch"] = {"returns": full(g), "params": full(gm.params), "logLikelihood": gm.loglikelihood}

losses = np.array(r(rng.standard_t(4, size=1500)))
u = np.quantile(losses, 0.95)
ex = losses[losses > u] - u
c, _, s = stats.genpareto.fit(ex, floc=0)
out["tails"] = {"losses": full(losses), "shape": c, "scale": s, "threshold": u}

a = rng.standard_t(6, size=(300, 2))
a[:, 1] = 0.6 * a[:, 0] + 0.8 * a[:, 1]
a = np.array(r(a))
out["dependence"] = {
    "x": full(a[:, 0]),
    "y": full(a[:, 1]),
    "pearson": stats.pearsonr(a[:, 0], a[:, 1])[0],
    "spearman": stats.spearmanr(a[:, 0], a[:, 1])[0],
    "kendall": stats.kendalltau(a[:, 0], a[:, 1])[0],
    "skew": stats.skew(a[:, 0]),
    "kurtosis": stats.kurtosis(a[:, 0], fisher=False),
    "covariance": full(np.cov(a.T)),
}

S = np.array(r(rng.normal(size=(6, 6))))
S = S @ S.T + np.eye(6)
out["linalg"] = {"a": [full(row) for row in S], "eigenvalues": full(np.sort(np.linalg.eigvalsh(S))[::-1]),
                 "inverse": [full(row) for row in np.linalg.inv(S)]}

R = np.array(r(rng.normal(size=(80, 8)) @ np.diag(np.linspace(0.5, 2, 8))))
cov, shrink = ledoit_wolf(R)
out["shrinkage"] = {"returns": [full(c) for c in R.T], "covariance": [full(row) for row in cov], "shrinkage": shrink}

pv = [0.001, 0.008, 0.039, 0.041, 0.042, 0.06, 0.074, 0.205, 0.212, 0.9]
out["multiple"] = {"p": pv, **{k: full(multipletests(pv, method=m)[1]) for k, m in
                   (("bonferroni", "bonferroni"), ("holm", "holm"), ("bh", "fdr_bh"))}}

path = pathlib.Path(__file__).parent.parent / "crates" / "edge" / "tests" / "fixtures" / "reference.json"
path.write_text(json.dumps(out))
print(path.stat().st_size, "bytes")
