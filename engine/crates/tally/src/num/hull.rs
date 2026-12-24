//! A distribution's `cdf`, `pdf`, `pmf`, `quantile` or `crps` at a point, and the values that hold
//! its extremes where a parameter or the point is only known to an interval.
//! Spec: L §5.16 (the closed list and its parameters), §5.15 (`crps`), §7.3 (a transcendental of
//! an interval takes the hull of its exact values over it).
//! Twin: engine/tools/refcore/dists.py (`cdf`, `pdf`, `pmf`, `validate_known`), hulls.py
//! (`monotone`, `density`, `masses`).
//! Invariants: a value is one `Real`, never a rounded number; every extreme over the intervals
//! is among the values [`Law::extremes`] gives, or it gives none or refuses as not built.

use super::big::{Big, BigRat, Side};
use super::bound::{Approx, Ends, Extreme, greater, lesser};
use super::discrete::{Chance, Trials};
use super::gamma::Gamma;
use super::normal::{Normal, Score};
use super::quantile::NoQuantile;
use super::rational::{Num, NumError};
use super::real::{CAP_BITS, Real};
use super::series::{self, LEAST_WORK, MOST_WORK, TOO_LONG};
use core::cmp::Ordering;

/// Which function of a distribution. L §5.16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// The chance of at most the point.
    Cdf,
    /// The density at the point.
    Pdf,
    /// The chance of the point.
    Pmf,
    /// The least value at which the `cdf` reaches the point, a level.
    Quantile,
    /// A normal forecast's `crps` at the point, the outcome (L §5.15).
    Crps,
}

/// A family of the closed list, `discrete` apart, its parameters in the order written.
/// L §5.16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// `normal(m, s)`.
    Normal,
    /// `lognormal(m, s)`.
    Lognormal,
    /// `exponential(rate)`.
    Exponential,
    /// `gamma(shape, scale)`.
    Gamma,
    /// `uniform(a, b)`.
    Uniform,
    /// `poisson(mean)`.
    Poisson,
    /// `binomial(n, p)`.
    Binomial,
    /// `negbin(mean, size)`.
    Negbin,
}

/// A function of a family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Law {
    /// Which function.
    pub reading: Reading,
    /// Of which family.
    pub family: Family,
}

/// What a parameter must be. L §5.16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Domain {
    /// Any number.
    Any,
    /// Above 0.
    Positive,
    /// From 0 to 1.
    Chance,
    /// A whole number, 0 or more.
    Count,
    /// A whole number, 1 or more.
    CountFromOne,
}

/// The most points [`Family::chance_points`] gives for one count: eight, each with three values.
const MOST_AT_A_COUNT: u64 = 24;

impl Domain {
    /// Whether it holds `v`. L §5.16.
    fn holds(self, v: &BigRat) -> Result<bool, NumError> {
        Ok(match self {
            Domain::Any => true,
            Domain::Positive => is_positive(v),
            Domain::Chance => !v.numer().is_negative() && v.compare(&rat(1))? != Ordering::Greater,
            Domain::Count => is_whole(v) && !v.numer().is_negative(),
            Domain::CountFromOne => is_whole(v) && is_positive(v),
        })
    }

    /// The interval its points in `ends` span: a count's are the whole numbers inside, no
    /// other, and it has one, its value (pick P31). L §7.3.
    fn points_in(self, ends: &Ends) -> Result<Ends, NumError> {
        Ok(match self {
            Domain::Any | Domain::Positive | Domain::Chance => ends.clone(),
            Domain::Count | Domain::CountFromOne => Ends {
                lo: BigRat::integer(ceil(&ends.lo)?),
                hi: BigRat::integer(floor(&ends.hi)?),
            },
        })
    }

    /// Whether a point of `ends` may be outside it. L §7.3.
    fn may_miss(self, ends: &Ends) -> Result<bool, NumError> {
        Ok(match self {
            Domain::Any => false,
            Domain::Positive => !is_positive(&ends.lo),
            Domain::Chance => !self.holds(&ends.lo)? || !self.holds(&ends.hi)?,
            Domain::Count | Domain::CountFromOne => !self.holds(&ends.lo)?,
        })
    }
}

impl Family {
    /// The parameters' names and what each must be, in the order written. L §5.16.
    fn parameters(self) -> &'static [(&'static str, Domain)] {
        match self {
            Family::Normal | Family::Lognormal => &[("m", Domain::Any), ("s", Domain::Positive)],
            Family::Exponential => &[("rate", Domain::Positive)],
            Family::Gamma => &[("shape", Domain::Positive), ("scale", Domain::Positive)],
            Family::Uniform => &[("a", Domain::Any), ("b", Domain::Any)],
            Family::Poisson => &[("mean", Domain::Positive)],
            Family::Binomial => &[("n", Domain::Count), ("p", Domain::Chance)],
            Family::Negbin => &[("mean", Domain::Positive), ("size", Domain::CountFromOne)],
        }
    }

    /// The first parameter that is invalid, by its place and name, `None` standing for one
    /// that isn't known: each by itself, then a uniform's b, which must be over a known a.
    /// L §5.16 (`RUN-PARAM`), §8.4.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn invalid(
        self,
        params: &[Option<Num>],
    ) -> Result<Option<(usize, &'static str)>, NumError> {
        for (at, ((name, domain), v)) in self.parameters().iter().zip(params).enumerate() {
            if let Some(v) = v
                && !domain.holds(&v.to_big())?
            {
                return Ok(Some((at, name)));
            }
        }
        if let (Family::Uniform, [Some(a), Some(b)]) = (self, params)
            && a.to_big().compare(&b.to_big())? != Ordering::Less
        {
            return Ok(Some((1, "b")));
        }
        Ok(None)
    }

    /// The intervals its parameters' points span ([`Domain::points_in`]). L §7.3.
    fn points_in(self, given: &[Ends]) -> Result<Vec<Ends>, NumError> {
        let named = self.parameters().iter().zip(given);
        named
            .map(|((_, domain), ends)| domain.points_in(ends))
            .collect()
    }

    /// Whether some value of the parameters' intervals is no distribution. L §7.3.
    fn may_be_invalid(self, params: &[Ends]) -> Result<bool, NumError> {
        for ((_, domain), ends) in self.parameters().iter().zip(params) {
            if domain.may_miss(ends)? {
                return Ok(true);
            }
        }
        match (self, params) {
            (Family::Uniform, [a, b]) => Ok(a.hi.compare(&b.lo)? != Ordering::Less),
            _ => Ok(false),
        }
    }
}

/// Parameters and a level that a quantile's extreme may stand at, or a count that a chance's may.
/// L §7.3.
type Corner = (Vec<BigRat>, BigRat);

impl Law {
    /// The function at its arguments' values, the point's last. L §5.16.
    ///
    /// # Errors
    ///
    /// As [`Law::at`]; a quantile's call is measured whole, its bound's corners with it.
    pub(super) fn value(self, args: &[Approx]) -> Result<Real, NumError> {
        let values: Vec<BigRat> = args.iter().map(|x| x.q.to_big()).collect();
        let (y, params) = values.split_last().ok_or(NumError::Invariant)?;
        if self.reading != Reading::Quantile || !args.iter().any(Approx::is_approx) {
            return self.at(params, y);
        }
        let held: Option<Vec<Ends>> = args.iter().map(Approx::held).collect();
        let corners = match held.as_deref().and_then(<[Ends]>::split_last) {
            Some((at, given)) => {
                let points = self.family.points_in(given)?;
                self.family.quantile_corners(&points, at)?
            }
            None => None,
        };
        let times = corners.map_or(Ok(1), |corners| one_more(corners.len()))?;
        self.family.quantile(params, y, times)
    }

    /// The function of the family with these valid parameters at `y`. L §5.16.
    ///
    /// # Errors
    ///
    /// `NumError::Domain` for a gamma's density at 0 with a shape below 1, which has none;
    /// `NumError::NotBuilt` for a count past 64 bits or a quantile of too much work; a sum's
    /// work is told where it is worked out.
    pub(super) fn at(self, params: &[BigRat], y: &BigRat) -> Result<Real, NumError> {
        match self.reading {
            Reading::Cdf => self.family.cdf(params, y),
            Reading::Pdf => self.family.pdf(params, y),
            Reading::Pmf => self.family.pmf(params, y),
            Reading::Quantile => self.family.quantile(params, y, 1),
            Reading::Crps => self.family.crps(params, y),
        }
    }

    /// Values among which stand the least and the greatest of the function over the
    /// intervals, the point's last; none where it has no value, or no greatest one, somewhere
    /// in them. None is worked out here, so the caller can tell the work of them all first.
    /// L §5.16, §7.3.
    ///
    /// - **A `cdf`** rises or falls with each argument while the others stand still, so its
    ///   extremes are at the corners; which way a normal's s turns it depends on the point's
    ///   side of m, and at a corner that is settled. A negbin's `size` is the exception: the
    ///   mean stands still while it changes, so every whole one inside is taken.
    /// - **A `quantile`** rises with the level, and with a parameter the way the `cdf` falls: at
    ///   two opposite corners. A level that may have none leaves it without a value.
    /// - **A normal's `crps`** rises as the point leaves m, and over s falls and then rises: the
    ///   greatest is at the greatest distance d and an end of s, the least at the least d and an
    ///   end of s, or at s = d / √(ln 2) where that lies inside (`score.rs`).
    /// - **A normal's `pdf`** falls as the point leaves m, and over s rises to s = |y − m| and
    ///   falls from there: the greatest is at the least distance and the s nearest it, the
    ///   least at the greatest distance and an end of s.
    /// - **Another `pdf`** has them on the edges of the box the intervals make, each argument but
    ///   one at an end: at the edge's ends or where it turns there ([`Law::on_edges`]).
    /// - **A `pmf`** of one interval has them so too; of more, at [`Law::chances`].
    ///
    /// # Errors
    ///
    /// `NumError::NotBuilt`.
    pub(super) fn extremes(self, held: &[Ends]) -> Result<Option<Vec<Real>>, NumError> {
        let Some((at, given)) = held.split_last() else {
            return Err(NumError::Invariant);
        };
        let points = self.family.points_in(given)?;
        let params = points.as_slice();
        if self.family.may_be_invalid(params)? {
            return Ok(None);
        }
        match (self.reading, self.family, params) {
            (Reading::Cdf, _, _) => self.corners(params, at).map(Some),
            (Reading::Quantile, family, _) => {
                let Some(corners) = family.quantile_corners(params, at)? else {
                    return Ok(None);
                };
                let times = one_more(corners.len())?;
                let each = corners
                    .iter()
                    .map(|(row, q)| family.quantile(row, q, times));
                each.collect::<Result<Vec<Real>, NumError>>().map(Some)
            }
            (Reading::Crps, Family::Normal, [m, s]) => self.score_extremes((m, s), at).map(Some),
            (Reading::Crps, _, _) => Err(NumError::Invariant),
            (Reading::Pdf, Family::Normal, [m, s]) => self.bell_extremes((m, s), at).map(Some),
            (Reading::Pdf, _, _) => self.on_edges(params, at),
            (Reading::Pmf, _, _) => {
                let spread = params.iter().chain([at]);
                if spread.filter(|ends| ends.as_point().is_none()).count() > 1 {
                    return self.chances(params, at).map(Some);
                }
                self.on_edges(params, at)
            }
        }
    }

    /// A `cdf` at every corner of the box. L §7.3.
    fn corners(self, params: &[Ends], at: &Ends) -> Result<Vec<Real>, NumError> {
        let mut rows: Vec<Vec<BigRat>> = vec![Vec::new()];
        for ((_, domain), ends) in self.family.parameters().iter().zip(params) {
            rows = crossed(&rows, &self.family.points_of(*domain, ends)?);
        }
        let mut out = Vec::new();
        for row in &rows {
            for y in end_points(at) {
                out.push(self.at(row, &y)?);
            }
        }
        Ok(out)
    }

    /// The extremes of a normal's density. L §7.3.
    fn bell_extremes(self, (m, s): (&Ends, &Ends), at: &Ends) -> Result<Vec<Real>, NumError> {
        let Ends {
            lo: nearest,
            hi: farthest,
        } = distances(m, at)?;
        let turn = if s.holds(&nearest)? {
            nearest.clone()
        } else if nearest.compare(&s.lo)? == Ordering::Less {
            s.lo.clone()
        } else {
            s.hi.clone()
        };
        Ok(vec![
            self.at(&[rat(0), turn], &nearest)?,
            self.at(&[rat(0), s.lo.clone()], &farthest)?,
            self.at(&[rat(0), s.hi.clone()], &farthest)?,
        ])
    }

    /// The extremes of a normal's `crps`. L §5.15, §7.3.
    fn score_extremes(self, (m, s): (&Ends, &Ends), at: &Ends) -> Result<Vec<Real>, NumError> {
        let Ends {
            lo: nearest,
            hi: farthest,
        } = distances(m, at)?;
        let mut out = Vec::new();
        for d in [&nearest, &farthest] {
            for spread in end_points(s) {
                out.push(self.at(&[rat(0), spread], d)?);
            }
        }
        // the low point lies inside where (d / s.hi)² ≤ ln 2 ≤ (d / s.lo)²
        let square = |spread: &BigRat| nearest.mul(&spread.recip()?)?.power(2);
        if log_is_inside(&rat(2), &square(&s.hi)?, &square(&s.lo)?)? {
            out.push(Real::normal(Normal::LeastCrps).affine_at(&nearest, &rat(0))?);
        }
        Ok(out)
    }

    /// The extremes of a density on the edges of the box its intervals make, or of a chance of
    /// one interval on that; none for a gamma whose shape may be below 1 where the point may be
    /// 0, as its density has no greatest value there. L §5.16, §7.3.
    ///
    /// With the others still, it rises to a turn and falls in each argument, so its least is at
    /// a corner. Its greatest stands on an edge:
    ///
    /// - **exponential:** past 0 it falls in y, so at the least y; at 0 it is the rate;
    /// - **uniform:** 1 / (b − a) for the greatest a and the least b with a point between them:
    ///   the ends, or the point's own end where that is under every a or over every b;
    /// - **gamma:** a smaller scale and point of the same ratio r give a greater density, so the
    ///   point or the scale is at its least. At the least point, over the scale, the turn y / shape
    ///   rises with the shape (shape = r is under the shape's own turn, [`gamma_top`]), so it is
    ///   at the greatest shape or gives way to an end of the scale; the greatest scale has
    ///   shape ≤ r, where the density rises with the shape too. At the least scale, over the
    ///   point, the turn (shape − 1)·scale falls with the shape (shape = r + 1 is over its own
    ///   turn), so it is at the least shape or gives way to an end of the point; the greatest
    ///   point has shape ≥ r + 1, where the density falls with the shape too. What is left is
    ///   the shape's own turn at the least point and scale;
    /// - **lognormal:** with x = ln y, over m the top is at x; while that is inside, the density
    ///   falls in x and s: the least of each, or m at an end. A point over every m gives less
    ///   than a lower one. Under the least m, by d, the best s is d, or the end nearest it: with s
    ///   = d the density has a low point in x, at d = 1, and no top, so s or x is at an end.
    fn on_edges(self, params: &[Ends], at: &Ends) -> Result<Option<Vec<Real>>, NumError> {
        let all: Vec<&Ends> = params.iter().chain([at]).collect();
        let spread = |ends: &Ends| ends.as_point().is_none();
        if let (Family::Gamma, [shape, _]) = (self.family, params)
            && shape.lo.compare(&rat(1))? == Ordering::Less
            && at.holds(&rat(0))?
        {
            return Ok(None);
        }
        let Some(first) = all.iter().position(|ends| spread(ends)) else {
            let row: Vec<BigRat> = params.iter().map(|ends| ends.lo.clone()).collect();
            return Ok(Some(vec![self.at(&row, &at.lo)?]));
        };
        let mut out = Vec::new();
        for (which, ends) in all.iter().enumerate().filter(|(_, ends)| spread(ends)) {
            let mut rows: Vec<Vec<BigRat>> = vec![Vec::new()];
            for (other, held) in all.iter().enumerate() {
                let points = end_points(held);
                let one = if other == which { 1 } else { points.len() };
                let points: Vec<BigRat> = points.into_iter().take(one).collect();
                rows = crossed(&rows, &points);
            }
            for row in &rows {
                let (y, others) = row.split_last().ok_or(NumError::Invariant)?;
                let mut points = self
                    .family
                    .turns(self.reading, (others, y), (which, ends))?;
                if which != first {
                    // each corner is on an edge of the first interval
                    points.retain(|v| v != &ends.lo && v != &ends.hi);
                }
                out.extend(self.along(row, which, points)?);
                if self.family == Family::Lognormal {
                    out.extend(lognormal_peak((others, y), (which, ends))?);
                }
            }
        }
        if let (Family::Gamma, [shape, scale]) = (self.family, params) {
            out.extend(gamma_top(shape, &scale.lo, &at.lo)?);
        }
        Ok(Some(out))
    }

    /// The function at `points` of argument `which`, the others, the point last, standing at
    /// `row`. L §7.3.
    fn along(
        self,
        row: &[BigRat],
        which: usize,
        points: Vec<BigRat>,
    ) -> Result<Vec<Real>, NumError> {
        let mut out = Vec::with_capacity(points.len());
        for v in points {
            let mut moved = row.to_vec();
            *moved.get_mut(which).ok_or(NumError::Invariant)? = v;
            let (y, params) = moved.split_last().ok_or(NumError::Invariant)?;
            out.push(self.at(params, y)?);
        }
        Ok(out)
    }

    /// The extremes of a chance of two intervals or more: 0 where a point is no count, and over
    /// the counts k of the point's interval, for each n of the counts it is asked at
    /// ([`Family::counts`]) and t the parameter that is no count, a mean or a p. L §7.3.
    ///
    /// Over t alone the top is where the mean is k (for a binomial, n·p): t(k). For k below
    /// every such, t is at its least, for k over every one at its greatest, and over k alone the
    /// top is the mode: so of those k, the mode at an end of t, or an end of k. For the k between,
    /// the value at t(k) falls with k, or for a binomial falls and then rises: its ratio to the
    /// one before is, with e(x) = (1 + 1/x)^x, which grows with x to e, and k the one before,
    ///
    /// - poisson: e(k) / e;
    /// - negbin of size r: e(k) / (e(k + r)·(1 + 1/(k + r))), under 1, as e < (1 + 1/x)^(x + 1);
    /// - binomial: e(k) / e(n − k − 1), under 1 for k < n − k − 1.
    ///
    /// So the greatest is at the first or the last k between, or at an end of k.
    fn chances(self, params: &[Ends], at: &Ends) -> Result<Vec<Real>, NumError> {
        let mut out = Vec::new();
        let last = floor(&at.hi)?;
        let first = ceil(&at.lo)?;
        if at.as_point().is_none() || first.is_negative() || first.order(&last).is_gt() {
            out.push(known(0));
        }
        let first = if first.is_negative() {
            Big::zero()
        } else {
            first
        };
        if first.order(&last).is_gt() {
            return Ok(out);
        }
        let ks = Ends {
            lo: BigRat::integer(first),
            hi: BigRat::integer(last),
        };
        let counts = self.family.counts(params, &ks)?;
        let most = u64::try_from(counts.len()).ok();
        let least = most.and_then(|n| n.checked_mul(MOST_AT_A_COUNT)?.checked_mul(LEAST_WORK));
        if least.is_none_or(|least| least > MOST_WORK) {
            return Err(TOO_LONG);
        }
        for n in &counts {
            for (row, k) in self.family.chance_points(params, n, &ks)? {
                out.push(self.at(&row, &k)?);
            }
        }
        Ok(out)
    }
}

impl Family {
    /// The values of a parameter that an extreme can stand at while the others stand still: its
    /// interval's ends, and of a negbin's `size` every whole one inside.
    /// L §7.3.
    fn points_of(self, domain: Domain, ends: &Ends) -> Result<Vec<BigRat>, NumError> {
        match (self, domain) {
            (Family::Negbin, Domain::CountFromOne) => every_whole(ends),
            (
                _,
                Domain::Any
                | Domain::Positive
                | Domain::Chance
                | Domain::Count
                | Domain::CountFromOne,
            ) => Ok(end_points(ends)),
        }
    }

    /// The parameters and levels a quantile's extremes over the intervals stand among: the low
    /// level with each parameter where that makes it least, then the high one with the others.
    /// None, asked before any is listed, where a parameter may be invalid or a level have no
    /// quantile: such a bound has no ends. L §5.16, §7.3.
    fn quantile_corners(self, params: &[Ends], at: &Ends) -> Result<Option<Vec<Corner>>, NumError> {
        if self.may_be_invalid(params)? {
            return Ok(None);
        }
        for level in [&at.lo, &at.hi] {
            if NoQuantile::at(Some(self), level)?.is_some() {
                return Ok(None);
            }
        }
        let mut out = Vec::new();
        for (level, extreme) in [(&at.lo, Extreme::Least), (&at.hi, Extreme::Greatest)] {
            let mut rows: Vec<Vec<BigRat>> = vec![Vec::new()];
            for (which, ends) in params.iter().enumerate() {
                let points = self.quantile_points((which, ends), level, extreme)?;
                rows = crossed(&rows, &points);
            }
            out.extend(rows.into_iter().map(|row| (row, level.clone())));
        }
        Ok(Some(out))
    }

    /// Where in its interval the parameter in this place makes a quantile at `level` least or
    /// greatest: at one end, a negbin's `size` at any whole one. L §5.16, §7.3.
    fn quantile_points(
        self,
        (which, ends): (usize, &Ends),
        level: &BigRat,
        extreme: Extreme,
    ) -> Result<Vec<BigRat>, NumError> {
        let (_, domain) = self.parameters().get(which).ok_or(NumError::Invariant)?;
        let points = self.points_of(*domain, ends)?;
        if (self, *domain) == (Family::Negbin, Domain::CountFromOne) {
            return Ok(points);
        }
        let end = if self.quantile_rises(which, level)? == (extreme == Extreme::Greatest) {
            points.last()
        } else {
            points.first()
        };
        Ok(end.cloned().into_iter().collect())
    }

    /// Whether a quantile at `level` rises with this parameter, or stands still: a normal's
    /// m + s × z with s where z isn't below 0, an exponential's falls with the rate, and
    /// (1 − q) × a + q × b, a gamma's and a count's rise with each. L §5.16.
    fn quantile_rises(self, which: usize, level: &BigRat) -> Result<bool, NumError> {
        match (self, which) {
            (Family::Normal | Family::Lognormal, 1) => {
                let half = BigRat::from_reduced_i128(1, 2);
                Ok(level.compare(&half)? != Ordering::Less)
            }
            (Family::Exponential, _) => Ok(false),
            _ => Ok(true),
        }
    }

    /// `cdf`. L §5.16.
    fn cdf(self, params: &[BigRat], y: &BigRat) -> Result<Real, NumError> {
        let one_less = |r: Real| r.affine_at(&rat(-1), &rat(1));
        match (self, params) {
            (Family::Normal, [m, s]) => Ok(standard(y.add(&m.neg()?)?.mul(&s.recip()?)?)),
            (Family::Poisson | Family::Binomial | Family::Negbin, _) if y.numer().is_negative() => {
                Ok(known(0))
            }
            (Family::Lognormal | Family::Exponential | Family::Gamma, _) if !is_positive(y) => {
                Ok(known(0))
            }
            (Family::Lognormal, [m, s]) if y == &rat(1) => Ok(standard(m.neg()?.mul(&s.recip()?)?)),
            (Family::Lognormal, [m, s]) => Ok(Real::normal(Normal::Below(of_log(y, m, s)))),
            (Family::Exponential, [rate]) => one_less(Real::exp_at(&rate.mul(y)?.neg()?)?),
            (Family::Gamma, [a, scale]) => Ok(Real::gamma(Gamma::Lower {
                a: a.clone(),
                x: y.mul(&scale.recip()?)?,
            })),
            (Family::Uniform, [a, b]) => {
                if y.compare(a)? != Ordering::Greater {
                    return Ok(known(0));
                }
                if y.compare(b)? != Ordering::Less {
                    return Ok(known(1));
                }
                let below = y.add(&a.neg()?)?;
                Ok(Real::known(below.mul(&width(a, b)?.recip()?)?))
            }
            // at most k arrivals by the time `mean` when the (k + 1)-th comes after it
            (Family::Poisson, [mean]) => one_less(Real::gamma(Gamma::Lower {
                a: BigRat::integer(floor(y)?).add(&rat(1))?,
                x: mean.clone(),
            })),
            (Family::Binomial, [n, _]) if y.compare(n)? != Ordering::Less => Ok(known(1)),
            // no success, or none but successes, whatever the count
            (Family::Binomial, [_, p]) if p.numer().is_zero() => Ok(known(1)),
            (Family::Binomial, [_, p]) if p == &rat(1) => Ok(known(0)),
            (Family::Binomial, [n, p]) => {
                let trials = Trials::of(count(n)?, p)?;
                Ok(Real::chance(Chance::UpTo(trials, count(y)?)))
            }
            // fewer than `size` successes in y + `size` trials leave more failures than y
            (Family::Negbin, [mean, size]) => {
                let size = count(size)?;
                let trials = Trials::until(mean, size, count(y)?)?;
                let fewer = size.checked_sub(1).ok_or(NumError::Invariant)?;
                Ok(Real::chance(Chance::FailuresUpTo { trials, fewer }))
            }
            _ => Err(NumError::Invariant),
        }
    }

    /// `crps`: s × the standard one's at |y − m| / s. L §5.15.
    fn crps(self, params: &[BigRat], y: &BigRat) -> Result<Real, NumError> {
        let (Family::Normal, [m, s]) = (self, params) else {
            return Err(NumError::Invariant);
        };
        let away = y.add(&m.neg()?)?.mul(&s.recip()?)?;
        let z = if away.numer().is_negative() {
            away.neg()?
        } else {
            away
        };
        Real::normal(Normal::Crps(z)).affine_at(s, &rat(0))
    }

    /// `pdf`. L §5.16.
    fn pdf(self, params: &[BigRat], y: &BigRat) -> Result<Real, NumError> {
        match (self, params) {
            (Family::Normal, [m, s]) => {
                let per = s.recip()?;
                let z = Score::Rational(y.add(&m.neg()?)?.mul(&per)?);
                Real::normal(Normal::Density(z)).affine_at(&per, &rat(0))
            }
            (Family::Lognormal, _) if !is_positive(y) => Ok(known(0)),
            (Family::Lognormal, [m, s]) => {
                let z = if y == &rat(1) {
                    Score::Rational(m.neg()?.mul(&s.recip()?)?)
                } else {
                    of_log(y, m, s)
                };
                Real::normal(Normal::Density(z)).affine_at(&y.mul(s)?.recip()?, &rat(0))
            }
            (Family::Exponential | Family::Gamma, _) if y.numer().is_negative() => Ok(known(0)),
            (Family::Exponential, [rate]) => {
                Real::exp_at(&rate.mul(y)?.neg()?)?.affine_at(rate, &rat(0))
            }
            (Family::Gamma, [a, scale]) if y.numer().is_zero() => match a.compare(&rat(1))? {
                Ordering::Less => Err(NumError::Domain),
                Ordering::Equal => Ok(Real::known(scale.recip()?)),
                Ordering::Greater => Ok(known(0)),
            },
            (Family::Gamma, [a, scale]) => Real::gamma(Gamma::Mass {
                a: a.clone(),
                x: y.mul(&scale.recip()?)?,
            })
            .affine_at(&a.mul(&y.recip()?)?, &rat(0)),
            (Family::Uniform, [a, b]) => {
                let outside = y.compare(a)? == Ordering::Less || y.compare(b)? == Ordering::Greater;
                if outside {
                    return Ok(known(0));
                }
                Ok(Real::known(width(a, b)?.recip()?))
            }
            _ => Err(NumError::Invariant),
        }
    }

    /// `pmf`: 0 at a point that is no whole number of 0 or more. L §5.16.
    fn pmf(self, params: &[BigRat], y: &BigRat) -> Result<Real, NumError> {
        if !is_whole(y) || y.numer().is_negative() {
            return Ok(known(0));
        }
        match (self, params) {
            (Family::Poisson, [mean]) => Ok(Real::gamma(Gamma::Mass {
                a: y.clone(),
                x: mean.clone(),
            })),
            (Family::Binomial, [n, _]) if y.compare(n)? == Ordering::Greater => Ok(known(0)),
            // no success, or none but successes, whatever the count
            (Family::Binomial, [n, p]) if p.numer().is_zero() || p == &rat(1) => {
                let sure = n.mul(p)?;
                Ok(known(i128::from(y == &sure)))
            }
            (Family::Binomial, [n, p]) => {
                let trials = Trials::of(count(n)?, p)?;
                Ok(Real::chance(Chance::At(trials, count(y)?)))
            }
            (Family::Negbin, [mean, size]) => {
                let size = count(size)?;
                let trials = Trials::until(mean, size, count(y)?)?;
                Ok(Real::chance(Chance::FailuresAt { trials, size }))
            }
            _ => Err(NumError::Invariant),
        }
    }

    /// The points of argument `which` over `ends` that hold a density's or a chance's
    /// extremes, the others standing at `row` and `y`: the ends, and each rational inside
    /// where the function turns or jumps. L §7.3.
    ///
    /// With the others still, by the sign of the logarithm's slope:
    ///
    /// - exponential: r·e^(−r·y) rises in r to 1/y; in y it jumps up at 0 and falls;
    /// - gamma: in the scale it rises to y / shape, in y to (shape − 1)·scale, with a jump at
    ///   0; over the shape its turn is no rational ([`gamma_top`]);
    /// - uniform: a jump where an end meets y, and it falls with the width;
    /// - lognormal: over s, at a point of 1, it turns at |m|; its other turns are no rationals
    ///   ([`lognormal_peak`]);
    /// - poisson and negbin in the mean: to y; binomial in p: to y / n;
    /// - a chance over the point is 0 between whole numbers, and over the whole ones rises to
    ///   the family's mode and falls;
    /// - binomial in n: the chance is 0 below y, and n + 1 trials give at least that of n while
    ///   (n + 1)·p ≤ y, so it rises to n = ⌊y / p⌋ and falls; at a p of 0 it stands still;
    /// - negbin's size: every whole one inside.
    fn turns(
        self,
        reading: Reading,
        (row, y): (&[BigRat], &BigRat),
        (which, ends): (usize, &Ends),
    ) -> Result<Vec<BigRat>, NumError> {
        if reading == Reading::Pmf && which == row.len() {
            return self.whole_points(row, ends);
        }
        let turns = match (self, row, which) {
            (Family::Exponential, [_], 0) if is_positive(y) => vec![y.recip()?],
            (Family::Gamma, [a, _], 1) => vec![y.mul(&a.recip()?)?],
            (Family::Gamma, [a, scale], 2) => {
                vec![rat(0), a.add(&rat(-1))?.mul(scale)?]
            }
            (Family::Lognormal, [m, _], 1) if y == &rat(1) => {
                vec![if m.numer().is_negative() {
                    m.neg()?
                } else {
                    m.clone()
                }]
            }
            (Family::Uniform, [_, _], 0 | 1)
            | (Family::Poisson, [_], 0)
            | (Family::Negbin, [_, _], 0) => vec![y.clone()],
            (Family::Uniform, [a, b], 2) => vec![a.clone(), b.clone()],
            (Family::Negbin, [_, _], 1) => return every_whole(ends),
            (Family::Binomial, [_, p], 0) if is_positive(p) => {
                vec![BigRat::integer(floor(&y.mul(&p.recip()?)?)?)]
            }
            (Family::Binomial, [n, _], 1) if is_positive(n) => vec![y.mul(&n.recip()?)?],
            // falling, still, or a lognormal's
            _ => vec![rat(0)],
        };
        let mut points = end_points(ends);
        for turn in turns {
            if ends.holds(&turn)? {
                points.push(turn);
            }
        }
        Ok(points)
    }

    /// The points of a chance over an interval of its point: the first and the last whole
    /// number inside, the mode where it lies between them, and ½ for the fractions inside,
    /// where the chance is 0 as it is there. L §7.3.
    fn whole_points(self, row: &[BigRat], ends: &Ends) -> Result<Vec<BigRat>, NumError> {
        let mut points = vec![BigRat::from_reduced_i128(1, 2)];
        let (first, last) = (ceil(&ends.lo)?, floor(&ends.hi)?);
        if first.order(&last) == Ordering::Greater {
            return Ok(points);
        }
        let mode = self.mode(row)?;
        if mode.order(&first) == Ordering::Greater && mode.order(&last) == Ordering::Less {
            points.push(BigRat::integer(mode));
        }
        points.extend([BigRat::integer(first), BigRat::integer(last)]);
        Ok(points)
    }

    /// The count a chance rises to and falls from. A binomial's is the least of n and
    /// ⌊(n + 1)·p⌋, which is n + 1 at a p of 1 (pick P31). L §5.16.
    fn mode(self, row: &[BigRat]) -> Result<Big, NumError> {
        match (self, row) {
            (Family::Poisson, [mean]) => floor(mean),
            (Family::Binomial, [n, p]) => {
                let mode = floor(&n.add(&rat(1))?.mul(p)?)?;
                let most = floor(n)?;
                Ok(if mode.order(&most) == Ordering::Greater {
                    most
                } else {
                    mode
                })
            }
            (Family::Negbin, [mean, size]) => {
                floor(&size.add(&rat(-1))?.mul(mean)?.mul(&size.recip()?)?)
            }
            _ => Err(NumError::Invariant),
        }
    }

    /// The counts n that a chance's extremes over the box stand at, over the points `ks`: every
    /// size of a negbin; one number, not read, for a poisson; and a binomial's by this. L §7.3.
    ///
    /// With p still, n + 1 trials have the chance p·(that of k − 1 in n) + (1 − p)·(that of k in
    /// n), at most the greater: so the top is at the least n or the least k. At that k, for an n
    /// with k/n over every p, p is at its greatest and the chance rises to n = ⌊k/p⌋; with k/n
    /// under every p, p is at its least and the chance falls from there; and between, at p = k/n,
    /// it falls with n, its ratio to the one before being e(n − k) / e(n) (as in
    /// [`Law::chances`]). So n is an end, or beside k/p for an end of p.
    fn counts(self, params: &[Ends], ks: &Ends) -> Result<Vec<BigRat>, NumError> {
        let (n, p) = match (self, params) {
            (Family::Poisson, _) => return Ok(vec![rat(1)]),
            (Family::Negbin, [_, size]) => return every_whole(size),
            (Family::Binomial, [n, p]) => (n, p),
            _ => return Err(NumError::Invariant),
        };
        let mut out = end_points(n);
        for end in end_points(p).into_iter().filter(is_positive) {
            let turn = ks.lo.mul(&end.recip()?)?;
            for whole in [floor(&turn)?, ceil(&turn)?] {
                let whole = BigRat::integer(whole);
                if n.holds(&whole)? && !out.contains(&whole) {
                    out.push(whole);
                }
            }
        }
        Ok(out)
    }

    /// The parameters and the counts k that a chance's extremes at the count `n` stand among
    /// ([`Law::chances`]): for each k at an end of `ks`, a mode or beside a mean, the other
    /// parameter at its ends and where the mean is k. L §7.3.
    fn chance_points(
        self,
        params: &[Ends],
        n: &BigRat,
        ks: &Ends,
    ) -> Result<Vec<Corner>, NumError> {
        let (t, per) = match (self, params) {
            (Family::Poisson, [mean]) | (Family::Negbin, [mean, _]) => (mean, rat(1)),
            (Family::Binomial, [_, p]) => (p, n.clone()),
            _ => return Err(NumError::Invariant),
        };
        let row = |free: BigRat| match params {
            [_] => vec![free],
            _ if self == Family::Binomial => vec![n.clone(), free],
            _ => vec![free, n.clone()],
        };
        let mut counts = end_points(ks);
        for end in end_points(t) {
            let mean = end.mul(&per)?;
            for k in [floor(&mean)?, ceil(&mean)?, self.mode(&row(end))?] {
                counts.push(BigRat::integer(k));
            }
        }
        let mut out = Vec::new();
        for k in counts {
            if !ks.holds(&k)? {
                continue;
            }
            let mut points = end_points(t);
            if is_positive(&per) {
                let own = k.mul(&per.recip()?)?;
                if t.holds(&own)? {
                    points.push(own);
                }
            }
            for free in points {
                let corner = (row(free), k.clone());
                if !out.contains(&corner) {
                    out.push(corner);
                }
            }
        }
        Ok(out)
    }
}

/// The greatest density of a gamma of the least `scale` at the least point `y` over its shape,
/// where it may stand inside `shape`; no rational. With r = `y` / `scale`, one more of the shape a
/// makes the density r/a times itself: it is the same at r and r + 1, and its logarithm is
/// concave in the shape, so its top is between those. L §5.16, §7.3.
fn gamma_top(shape: &Ends, scale: &BigRat, y: &BigRat) -> Result<Option<Real>, NumError> {
    if !is_positive(y) {
        return Ok(None);
    }
    let x = y.mul(&scale.recip()?)?;
    let low = greater(shape.lo.clone(), x.clone())?;
    let high = lesser(shape.hi.clone(), x.add(&rat(1))?)?;
    if low.compare(&high)? != Ordering::Less {
        return Ok(None);
    }
    let top = Real::gamma(Gamma::Top { x, low, high });
    top.affine_at(&y.recip()?, &rat(0)).map(Some)
}

/// The greatest density of a lognormal over the interval `ends` of argument `which`, where
/// that stands inside it and is no value at a rational: over m at m = ln x, over s at
/// s = |ln x − m| for an x that isn't 1, over x at x = e^(m − s²). L §5.16, §7.3.
fn lognormal_peak(
    (row, x): (&[BigRat], &BigRat),
    (which, ends): (usize, &Ends),
) -> Result<Option<Real>, NumError> {
    let [m, s] = row else {
        return Err(NumError::Invariant);
    };
    if which < row.len() && !is_positive(x) {
        return Ok(None);
    }
    match which {
        // φ(0) / (x·s)
        0 => {
            if !log_is_inside(x, &ends.lo, &ends.hi)? {
                return Ok(None);
            }
            let top = Real::normal(Normal::Bell(rat(0)));
            top.affine_at(&x.mul(s)?.recip()?, &rat(0)).map(Some)
        }
        1 if x == &rat(1) => Ok(None),
        // e^(−½) / (x·√(2π)·|ln x − m|)
        1 => {
            let above = log_is_inside(x, &m.add(&ends.lo)?, &m.add(&ends.hi)?)?;
            let low = m.add(&ends.hi.neg()?)?;
            if !above && !log_is_inside(x, &low, &m.add(&ends.lo.neg()?)?)? {
                return Ok(None);
            }
            let top = Real::normal(Normal::Spread {
                x: x.clone(),
                m: m.clone(),
                least: ends.lo.clone(),
            });
            top.affine_at(&x.recip()?, &rat(0)).map(Some)
        }
        // e^(s²/2 − m) / (s·√(2π))
        _ => {
            let turn = m.add(&s.mul(s)?.neg()?)?;
            let below = !is_positive(&ends.lo) || log_order(&ends.lo, &turn)? != Ordering::Greater;
            let above = is_positive(&ends.hi) && log_order(&ends.hi, &turn)? != Ordering::Less;
            if !below || !above {
                return Ok(None);
            }
            let y = s.mul(s)?.mul(&BigRat::from_reduced_i128(1, 2))?;
            let top = Real::normal(Normal::Bell(y.add(&m.neg()?)?));
            top.affine_at(&s.recip()?, &rat(0)).map(Some)
        }
    }
}

/// Whether ln x is from `lo` to `hi`. L §7.3.
fn log_is_inside(x: &BigRat, lo: &BigRat, hi: &BigRat) -> Result<bool, NumError> {
    let (from_lo, from_hi) = (log_order(x, lo)?, log_order(x, hi)?);
    Ok(from_lo != Ordering::Less && from_hi != Ordering::Greater)
}

/// ln x against the rational c, for x above 0: exact at x = 1; elsewhere ln x is no rational
/// (Lindemann), so an enclosure fine enough tells them apart. One the last precision leaves
/// undecided is given as equal, which only adds a value to a hull. L §7.3.
fn log_order(x: &BigRat, c: &BigRat) -> Result<Ordering, NumError> {
    if x == &rat(1) {
        return rat(0).compare(c);
    }
    let mut bits = 64;
    while bits <= CAP_BITS {
        let log = series::ln(x, bits)?;
        let one = log.one()?;
        let at = |end: &Big| end.mul(c.denom());
        let against = one.mul(c.numer())?;
        if at(log.lo())?.order(&against) == Ordering::Greater {
            return Ok(Ordering::Greater);
        }
        if at(log.hi())?.order(&against) == Ordering::Less {
            return Ok(Ordering::Less);
        }
        bits = bits.checked_mul(2).ok_or(NumError::Invariant)?;
    }
    Ok(Ordering::Equal)
}

/// Φ(z), ½ at 0. L §7.3.
fn standard(z: BigRat) -> Real {
    if z.numer().is_zero() {
        return Real::known(BigRat::from_reduced_i128(1, 2));
    }
    Real::normal(Normal::Below(Score::Rational(z)))
}

/// (ln y − m) / s. L §5.16.
fn of_log(y: &BigRat, m: &BigRat, s: &BigRat) -> Score {
    Score::OfLog {
        x: y.clone(),
        m: m.clone(),
        s: s.clone(),
    }
}

/// b − a. L §5.16.
fn width(a: &BigRat, b: &BigRat) -> Result<BigRat, NumError> {
    b.add(&a.neg()?)
}

/// The least and the greatest distance of a point of `at` from an m of `m`. L §7.3.
pub(super) fn distances(m: &Ends, at: &Ends) -> Result<Ends, NumError> {
    let (low, high) = (at.lo.add(&m.hi.neg()?)?, at.hi.add(&m.lo.neg()?)?);
    let (below, above) = (low.neg()?, high.clone());
    let farthest = if below.compare(&above)? == Ordering::Greater {
        below
    } else {
        above
    };
    let nearest = if is_positive(&low) {
        low
    } else if high.numer().is_negative() {
        high.neg()?
    } else {
        rat(0)
    };
    Ok(Ends {
        lo: nearest,
        hi: farthest,
    })
}

/// Each row with each point added at its end. L §7.3.
fn crossed(rows: &[Vec<BigRat>], points: &[BigRat]) -> Vec<Vec<BigRat>> {
    let mut out = Vec::new();
    for row in rows {
        for point in points {
            let mut longer = row.clone();
            longer.push(point.clone());
            out.push(longer);
        }
    }
    out
}

/// The interval's ends, one where they are the same. L §7.3.
fn end_points(ends: &Ends) -> Vec<BigRat> {
    if ends.as_point().is_some() {
        return vec![ends.lo.clone()];
    }
    vec![ends.lo.clone(), ends.hi.clone()]
}

/// `corners` and the value itself. L §7.3.
fn one_more(corners: usize) -> Result<u64, NumError> {
    let corners = u64::try_from(corners).map_err(|_| NumError::Invariant)?;
    corners.checked_add(1).ok_or(NumError::Invariant)
}

/// Every whole number inside, none taken where a value at each, of the least work there is,
/// would already pass a call's [`MOST_WORK`]. L §7.3.
fn every_whole(ends: &Ends) -> Result<Vec<BigRat>, NumError> {
    let (mut next, last) = (ceil(&ends.lo)?, floor(&ends.hi)?);
    let many = last.sub(&next)?.to_u64();
    let least = many.and_then(|many| many.checked_mul(LEAST_WORK));
    if least.is_none_or(|least| least > MOST_WORK) {
        return Err(TOO_LONG);
    }
    let mut out = Vec::new();
    while next.order(&last) != Ordering::Greater {
        out.push(BigRat::integer(next.clone()));
        next = next.add(&Big::from_u128(1))?;
    }
    Ok(out)
}

/// The whole number at or below `v`, 0 or more, as a count: past 64 bits it is too much work.
/// L §5.16.
pub(super) fn count(v: &BigRat) -> Result<u64, NumError> {
    floor(v)?.to_u64().ok_or(TOO_LONG)
}

/// The whole number at or below `v`. L §7.1.
fn floor(v: &BigRat) -> Result<Big, NumError> {
    v.numer().div_floor(v.denom())
}

/// The whole number at or above `v`. L §7.1.
fn ceil(v: &BigRat) -> Result<Big, NumError> {
    v.numer().div_to(v.denom(), Side::Above)
}

/// Whether `v` is a whole number. L §7.1.
fn is_whole(v: &BigRat) -> bool {
    v.denom() == &Big::from_u128(1)
}

/// Whether `v` is above 0. L §7.1.
fn is_positive(v: &BigRat) -> bool {
    !v.numer().is_zero() && !v.numer().is_negative()
}

/// The whole number `v` as a fraction. L §7.1.
pub(super) fn rat(v: i128) -> BigRat {
    BigRat::from_reduced_i128(v, 1)
}

/// The whole number `v` as a value. L §7.3.
fn known(v: i128) -> Real {
    Real::known(rat(v))
}

#[cfg(test)]
mod tests {
    use super::{Family, Law, Reading};
    use crate::num::big::{Big, BigRat};
    use crate::num::bound::{Approx, Ends, Function, Precision};
    use crate::num::real::{CAP_BITS, Real};
    use crate::num::{Num, NumError};
    use Family::{Binomial, Exponential, Gamma, Lognormal, Negbin, Normal, Poisson, Uniform};
    use Reading::{Cdf, Crps, Pdf, Pmf, Quantile};

    /// A test's number: `2.5` or `1/3`, exactly.
    fn n(text: &str) -> Num {
        if let Some((top, bottom)) = text.split_once('/') {
            return n(top).checked_div(&n(bottom)).expect("a fraction");
        }
        Num::parse_decimal(text).expect("a decimal")
    }

    /// The function at the arguments of `at`, `0, 1, -1`: the parameters, then the point.
    fn law(reading: Reading, family: Family, at: &str) -> Result<Real, NumError> {
        let at: Vec<BigRat> = at.split(", ").map(|text| n(text).to_big()).collect();
        let (y, params) = at.split_last().expect("a point");
        Law { reading, family }.at(params, y)
    }

    /// The extremes over the arguments of `held`, `0, 1..2, 3`, to six places: the least, the
    /// greatest.
    fn hull(
        reading: Reading,
        family: Family,
        held: &str,
    ) -> Result<Option<(String, String)>, NumError> {
        let held: Vec<Ends> = held
            .split(", ")
            .map(|text| {
                let (lo, hi) = text.split_once("..").unwrap_or((text, text));
                let (lo, hi) = (n(lo).to_big(), n(hi).to_big());
                Ends { lo, hi }
            })
            .collect();
        let Some(values) = (Law { reading, family }).extremes(&held)? else {
            return Ok(None);
        };
        let step = Num::ratio(1, 1_000_000)?;
        let mut sorted = Vec::new();
        for v in &values {
            sorted.push(v.nearest(&step, CAP_BITS)?.q);
        }
        sorted.sort_by(|a, b| a.compare(b).expect("an order"));
        let text = |v: Option<&Num>| v.expect("a value").to_text();
        Ok(Some((text(sorted.first())?, text(sorted.last())?)))
    }

    #[test]
    fn known_digits() {
        // L §5.16, §7.3; the digits by T's second method, which shares no series with these
        let rows = [
            (Cdf, Normal, "0, 1, 1", "0.841344746068542948585232545632"),
            (Cdf, Normal, "0, 1, -1", "0.158655253931457051414767454368"),
            (
                Cdf,
                Normal,
                "1, 2, 4.92",
                "0.975002104851779565863415730959",
            ),
            (Cdf, Normal, "0, 1, -6", "0.000000000986587645037698140701"),
            (
                Cdf,
                Normal,
                "0, 1, 0.001",
                "0.500398942213911062584590322444",
            ),
            (Pdf, Normal, "1, 2, 3", "0.120985362259571674898915096468"),
            (Pdf, Normal, "0, 1, 0", "0.398942280401432677939946059934"),
            (
                Cdf,
                Lognormal,
                "0, 0.5, 1.25",
                "0.672305064288457541736943607917",
            ),
            (
                Pdf,
                Lognormal,
                "0, 0.5, 1.25",
                "0.577803754559389487120967176866",
            ),
            (
                Cdf,
                Lognormal,
                "-0.5, 0.5, 1",
                "0.841344746068542948585232545632",
            ),
            (
                Pdf,
                Lognormal,
                "-1, 1, 1",
                "0.241970724519143349797830192936",
            ),
            (
                Cdf,
                Exponential,
                "2, 0.5",
                "0.632120558828557678404476229839",
            ),
            (Cdf, Gamma, "2, 3, 3", "0.264241117657115356808952459677"),
            (Cdf, Gamma, "0.5, 1, 1", "0.842700792949714869341220635083"),
            (Cdf, Gamma, "2.5, 2, 6", "0.693781081586721599120609708903"),
            (Cdf, Gamma, "0.01, 1, 5", "0.999988246480587249151380726384"),
            (Pdf, Gamma, "2.5, 2, 6", "0.097304346659282920451180828225"),
            (Pdf, Gamma, "0.01, 1, 5", "0.000013772683123789680405433128"),
            (Pmf, Poisson, "1, 0", "0.367879441171442321595523770161"),
            (Pmf, Poisson, "2.5, 3", "0.213763017249736445753980923092"),
            (Pmf, Poisson, "30, 40", "0.013943463479967737322723071313"),
            (Cdf, Poisson, "1, 0.9", "0.367879441171442321595523770161"),
            (Cdf, Poisson, "2.5, 3", "0.757576133133065963752108391436"),
            (Cdf, Poisson, "30, 40.5", "0.967690425834125700933062064337"),
        ];
        let half = Num::ratio(1, 1_000_000_000_000_000).expect("1e-15");
        let step = half.checked_mul(&half).expect("1e-30");
        for (reading, family, at, expected) in rows {
            let real = law(reading, family, at).expect("a value");
            let got = real.nearest(&step, CAP_BITS).map(|rounded| rounded.q);
            assert_eq!(got, Ok(n(expected)), "{reading:?} {family:?} {at}");
        }
    }

    #[test]
    fn a_rational_value_is_exact() {
        // L §5.16: 0 below the support, 1 past it, ½ in a normal's middle, the exact families
        let rows = [
            (Cdf, Normal, "3, 2, 3", "0.5"),
            (Cdf, Lognormal, "0, 2, 1", "0.5"),
            (Cdf, Lognormal, "0, 2, 0", "0"),
            (Pdf, Lognormal, "0, 2, 0", "0"),
            (Cdf, Exponential, "2, 0", "0"),
            (Pdf, Exponential, "2, 0", "2"),
            (Pdf, Exponential, "2, -1", "0"),
            (Cdf, Gamma, "2, 1, -1", "0"),
            (Pdf, Gamma, "1, 4, 0", "0.25"),
            (Pdf, Gamma, "2, 4, 0", "0"),
            (Cdf, Uniform, "1, 3, 1", "0"),
            (Cdf, Uniform, "1, 3, 1.5", "0.25"),
            (Cdf, Uniform, "1, 3, 3", "1"),
            (Pdf, Uniform, "1, 3, 3", "0.5"),
            (Pdf, Uniform, "1, 3, 3.1", "0"),
            (Cdf, Poisson, "1, -1", "0"),
            (Pmf, Poisson, "1, 0.5", "0"),
            (Cdf, Binomial, "2, 0.5, 1.5", "0.75"),
            (Cdf, Binomial, "2, 0.5, 2", "1"),
            (
                Cdf,
                Binomial,
                "1000000000000000000000, 0.5, 1000000000000000000000",
                "1",
            ),
            (Pmf, Binomial, "2, 0.5, 1", "0.5"),
            (Pmf, Binomial, "2, 0.5, 3", "0"),
            // a p of 0 or 1 needs no sum, whatever the count
            (Cdf, Binomial, "100000000000000000000, 1, 5", "0"),
            (Cdf, Binomial, "100000000000000000000, 0, 5", "1"),
            (Pmf, Binomial, "100000000000000000000, 1, 5", "0"),
            (
                Pmf,
                Binomial,
                "100000000000000000000, 1, 100000000000000000000",
                "1",
            ),
            (Pmf, Binomial, "100000000000000000000, 0, 0", "1"),
            (Pmf, Binomial, "0, 0, 0", "1"),
            (Cdf, Negbin, "2, 2, 1", "0.5"),
            (Pmf, Negbin, "2, 2, 1", "0.25"),
        ];
        for (reading, family, at, expected) in rows {
            let real = law(reading, family, at).expect("a value");
            let got = real.exact().expect("digits");
            assert_eq!(got, Some(n(expected)), "{reading:?} {family:?} {at}");
        }
        let none = law(Pdf, Gamma, "0.5, 1, 0");
        assert_eq!(none, Err(NumError::Domain), "a density with no value at 0");
    }

    #[test]
    fn an_invalid_parameter_is_named() {
        // L §5.16: each by itself, in the order written; one that isn't known is passed over
        let rows = [
            (Normal, "0, 0", Some((1, "s"))),
            (Exponential, "-1", Some((0, "rate"))),
            (Gamma, "0, -1", Some((0, "shape"))),
            (Gamma, "?, -1", Some((1, "scale"))),
            (Uniform, "1, 1", Some((1, "b"))),
            (Uniform, "?, 1", None),
            (Poisson, "0", Some((0, "mean"))),
            (Binomial, "2.5, 2", Some((0, "n"))),
            (Binomial, "0, 1", None),
            (Binomial, "0, 1.1", Some((1, "p"))),
            (Negbin, "1, 0", Some((1, "size"))),
            (Negbin, "1, 1", None),
        ];
        for (family, params, expected) in rows {
            let given: Vec<Option<Num>> = params
                .split(", ")
                .map(|text| (text != "?").then(|| n(text)))
                .collect();
            assert_eq!(family.invalid(&given), Ok(expected), "{family:?} {params}");
        }
    }

    #[test]
    fn the_extremes_hold_every_turn() {
        // L §7.3, by textbook formulas in Python's decimal: a density's top inside its
        // interval, a jump at the support's edge, a mode between two counts
        let rows = [
            (Cdf, Normal, "0, 1, -1..1", "0.158655", "0.841345"),
            (Cdf, Normal, "0, 1..2, 0", "0.5", "0.5"),
            // the top at the mean, the least at the far point and s = 1
            (Pdf, Normal, "0, 1, -1..1", "0.241971", "0.398942"),
            (Pdf, Normal, "0, 1..2, -1..3", "0.004432", "0.398942"),
            // at a distance of 1.5, s turns at 1.5
            (Pdf, Normal, "0, 1..2, 1.5", "0.129518", "0.161314"),
            // r × e^(−r) tops at r = 1; the density jumps up at 0
            (Pdf, Exponential, "0.5..2, 1", "0.270671", "0.367879"),
            (Pdf, Exponential, "2, -1..1", "0", "2"),
            // the mode (shape − 1) × scale, and the scale y / shape
            (Pdf, Gamma, "2, 1, 0.5..2", "0.270671", "0.367879"),
            (Pdf, Gamma, "2, 0.25..1, 1", "0.29305", "0.541341"),
            // the mode e^(m − s²); at 1, s turns at |m|; at 2, s at ln 2 and m at ln 2
            (Pdf, Lognormal, "0, 1, 0.1..1", "0.28159", "0.657745"),
            (Pdf, Lognormal, "-1, 0.5..2, 1", "0.107982", "0.241971"),
            (Pdf, Lognormal, "0, 0.5..2, 2", "0.093922", "0.174545"),
            (Pdf, Lognormal, "0..1, 1, 2", "0.156874", "0.199471"),
            (Pdf, Uniform, "1, 2..5, 3", "0", "0.5"),
            (Pdf, Uniform, "0..2, 5, 1", "0", "0.25"),
            (Pdf, Uniform, "1, 3, 2..4", "0", "0.5"),
            // a mean of 2 is the top at a point of 2; between whole counts there is no chance
            (Pmf, Poisson, "1..3, 2", "0.18394", "0.270671"),
            (Pmf, Poisson, "2.5, 2.2..2.8", "0", "0"),
            (Pmf, Poisson, "2.5, 0..5", "0", "0.256516"),
            (Pmf, Binomial, "4, 0.25..1, 2", "0", "0.375"),
            (Pmf, Binomial, "2..6, 0.5, 2", "0.234375", "0.375"),
            (Pmf, Negbin, "2, 1..3, 1", "0.222222", "0.2592"),
            (Pmf, Negbin, "1..3, 2, 2", "0.148148", "0.1875"),
            // the ends of each domain: at a p of 1 every trial is a success, so the mode is n
            // and no more, at 0 none is
            (Pmf, Binomial, "2, 1, 0..4", "0", "1"),
            (Pmf, Binomial, "2, 0, -1..1", "0", "1"),
            (Pmf, Binomial, "0, 1, -1..1", "0", "1"),
            (Pmf, Binomial, "2, 0..1, 1", "0", "0.5"),
            (Pmf, Binomial, "0..3, 1, 2", "0", "1"),
            (Pmf, Binomial, "0..3, 0, 0", "1", "1"),
            (Cdf, Binomial, "0..2, 0..1, 1", "0", "1"),
            (Pmf, Negbin, "2, 1, -1..3", "0", "0.333333"),
            (Pmf, Poisson, "0.5, -1..2", "0", "0.606531"),
            (Pdf, Gamma, "1, 1, -1..1", "0", "1"),
            // over n the top is at ⌊y / p⌋ = 6: C(6, 2) × 0.3² × 0.7⁴
            (Pmf, Binomial, "2..2000, 0.3, 2", "0", "0.324135"),
            // a count's points are the whole numbers inside, no other
            (Pmf, Binomial, "1.5..3.5, 0.5, 2", "0.25", "0.375"),
            (Cdf, Negbin, "2, 0.5..1.5, 1", "0.555556", "0.555556"),
            (Cdf, Binomial, "-0.5..0.5, 0.5, 0", "1", "1"),
            (Cdf, Negbin, "2, 1..3, 1", "0.4752", "0.555556"),
        ];
        for (reading, family, held, lo, hi) in rows {
            let expected = Some((lo.to_owned(), hi.to_owned()));
            let got = hull(reading, family, held);
            assert_eq!(got, Ok(expected), "{reading:?} {family:?} {held}");
        }
    }

    #[test]
    fn the_extremes_of_a_quantile_and_a_score() {
        // L §5.15, §5.16, §7.3, by T's second method: a quantile at the corners; a score at the
        // nearest and the farthest distance, over the deviation least at d / √(ln 2)
        let rows = [
            (Quantile, Normal, "0..1, 1..2, 0.25", "-1.34898", "0.32551"),
            (
                Quantile,
                Normal,
                "0, 1, 0.25..0.975",
                "-0.67449",
                "1.959964",
            ),
            (Quantile, Lognormal, "0, 1..2, 0.9", "3.602224", "12.976021"),
            (Quantile, Exponential, "1..2, 0.5", "0.346574", "0.693147"),
            (Quantile, Gamma, "2..3, 1, 0.5", "1.678347", "2.67406"),
            (Quantile, Uniform, "0..1, 3, 0.5..1", "1.5", "3"),
            // whole trials alone: 3, 4 and 5 at ½; two sizes of a mean of 2
            (Quantile, Binomial, "2.5..5.5, 0.5, 0.5", "1", "2"),
            (Quantile, Negbin, "2, 1..2, 0.5", "1", "1"),
            (Quantile, Poisson, "2..4, 0.5", "2", "4"),
            (Crps, Normal, "0, 0.5..3, 1", "0.594904", "0.832848"),
            (Crps, Normal, "0..1, 1, 0.5..3", "0.233695", "2.436575"),
            // the low point is under the interval, then over it
            (Crps, Normal, "0, 1..3, 0.5", "0.331404", "0.734253"),
            (Crps, Normal, "0, 0.1..0.5, 1", "0.726396", "0.943581"),
        ];
        for (reading, family, held, lo, hi) in rows {
            let expected = Some((lo.to_owned(), hi.to_owned()));
            let got = hull(reading, family, held);
            assert_eq!(got, Ok(expected), "{reading:?} {family:?} {held}");
        }
        // the value of a call whose bound has no corners, however many whole sizes it holds
        let root = Function::Sqrt(Approx::exact(n("16000001")));
        let real = root.real().expect("a root");
        let near = root.rounded(&real, &Precision::of(&n("4000")));
        let size = near.and_then(|near| near.checked_sub(&Approx::exact(n("3995"))));
        let size = size.expect("sqrt(16000001) to 4000, less 3995");
        let law = Law {
            reading: Quantile,
            family: Negbin,
        };
        let value = law.value(&[Approx::exact(n("5")), size, Approx::exact(n("0.5"))]);
        let value = value.expect("a value").exact().expect("a number");
        assert_eq!(value, Some(n("4")), "a size of 5 ± 2000");
        // a level or a deviation at an end that has no value
        let unbounded = [
            (Quantile, Normal, "0, 1, 0..0.5"),
            (Quantile, Normal, "0, 1, 0.5..1"),
            (Quantile, Uniform, "0, 1, 0.5..1.5"),
            (Quantile, Normal, "0, 0..1, 0.5"),
            (Crps, Normal, "0, 0..1, 1"),
        ];
        for (reading, family, held) in unbounded {
            let got = hull(reading, family, held);
            assert_eq!(got, Ok(None), "{reading:?} {family:?} {held}");
        }
    }

    #[test]
    fn the_extremes_over_a_box() {
        // L §7.3, the values refcore's hulls.py gives, which finds each top in its own way
        let rows = [
            (Pdf, Exponential, "0.5..2, 1..3", "0.004958", "0.367879"),
            (Pdf, Exponential, "1..2, -1..1", "0", "2"),
            (Pdf, Exponential, "0.1..0.2, 1..3", "0.074082", "0.163746"),
            (Pdf, Uniform, "0..2, 4..6, 1..1.5", "0", "0.4"),
            (Pdf, Uniform, "0..2, 4..6, 5..7", "0", "0.333333"),
            (Pdf, Uniform, "0..1, 4..5, 2..3", "0.2", "0.333333"),
            // m at the log of the point; x at m − s²; the point at its least; x under every m
            (Pdf, Lognormal, "0..1, 0.5..2, 2", "0.093922", "0.398942"),
            (Pdf, Lognormal, "0.5..1, 0.5..2, 0.1..2", "0", "0.747283"),
            (
                Pdf,
                Lognormal,
                "-1..0, 1.5..2, 0.01..0.02",
                "0.238823",
                "3.929169",
            ),
            (Pdf, Lognormal, "0..1, 0.25..0.5, 1.5..4", "0", "1.063846"),
            // the shape's own turn, alone and in a box; the point's; an end of the shape
            (Pdf, Gamma, "1..4, 1, 2", "0.135335", "0.287981"),
            (Pdf, Gamma, "1..4, 1..3, 2..5", "0.006738", "0.287981"),
            (Pdf, Gamma, "2..3, 1..2, 0.5..9", "0.001111", "0.367879"),
            (Pdf, Gamma, "2..3, 1..2, -1..9", "0", "0.367879"),
            (Pdf, Gamma, "1..3, 2..4, 0", "0", "0.5"),
            (
                Pdf,
                Gamma,
                "0.5..0.75, 1..2, 0.1..1",
                "0.207554",
                "1.614342",
            ),
            (Pdf, Gamma, "5..6, 0.5..1, 1..2", "0.003066", "0.390734"),
            (Pdf, Gamma, "0.01..0.5, 1, 0.001", "9.376418", "56.992504"),
            (Pmf, Poisson, "1.5..3.5, 1..4", "0", "0.334695"),
            (Pmf, Poisson, "2.5..2.75, 2.5..9", "0", "0.221583"),
            (Pmf, Binomial, "2, 0.5..0.6, 1..2", "0", "0.5"),
            (Pmf, Binomial, "6..9, 0.3..0.45, 2..5", "0", "0.329218"),
            (Pmf, Binomial, "20..30, 0.52..0.9, 11..12", "0", "0.179706"),
            (Pmf, Binomial, "4..12, 0.2..0.3, 3", "0.0256", "0.266828"),
            (Pmf, Negbin, "1.5..3.5, 1..4, 2..3", "0", "0.219479"),
            (Pmf, Negbin, "6.5..9, 3, 1..20", "0", "0.103525"),
            // no count at all, and none but below 0
            (Pmf, Poisson, "1..2, 0.25..0.75", "0", "0"),
            (Pmf, Poisson, "1..2, -3..-1", "0", "0"),
        ];
        for (reading, family, held, lo, hi) in rows {
            let expected = Some((lo.to_owned(), hi.to_owned()));
            let got = hull(reading, family, held);
            assert_eq!(got, Ok(expected), "{reading:?} {family:?} {held}");
        }
    }

    /// Seven numbers from `lo` to `hi`, a sixth of the way apart.
    fn points(ends: &Ends) -> Vec<BigRat> {
        let width = super::width(&ends.lo, &ends.hi).expect("a width");
        let sixth = width.mul(&BigRat::from_reduced_i128(1, 6));
        let sixth = sixth.expect("a sixth");
        let at = |i| ends.lo.add(&sixth.mul(&super::rat(i))?);
        (0..=6).map(|i| at(i).expect("a point")).collect()
    }

    #[test]
    fn nothing_in_a_box_passes_its_extremes() {
        // every point of a grid over the box, against the least and the greatest
        let rows = [
            (Pdf, Exponential, "0.25..3, 0.5..4"),
            (Pdf, Uniform, "0..2, 3..5, -1..6"),
            (Pdf, Lognormal, "-1..1, 0.5..1.5, 0.125..4"),
            (Pdf, Lognormal, "1.5..2, 1.25..2, 0.0625..1"),
            (Pdf, Lognormal, "-2..-1, 0.25..0.75, 0..1"),
            (Pdf, Gamma, "0.25..3, 0.5..2, 0.25..3"),
            (Pdf, Gamma, "1.5..4, 0.5..0.75, 1..2"),
            (Pdf, Gamma, "3..7, 1..5, 0.5..2"),
            (Pmf, Poisson, "0.5..9.5, 0..12"),
            (Pmf, Poisson, "2.25..2.75, 1..4"),
            (Pmf, Binomial, "3..15, 0.125..0.875, 0..12"),
            (Pmf, Binomial, "7..11, 0.3125..0.375, 3..11"),
            (Pmf, Binomial, "0..4, 0..1, 1..5"),
            (Pmf, Negbin, "1.5..4.5, 1..5, 0..8"),
            (Pmf, Negbin, "2.25..2.75, 2..6, 1..5"),
        ];
        let step = Num::ratio(1, 1_000_000_000_000).expect("1e-12");
        let of = |v: &Real| v.nearest(&step, CAP_BITS).expect("it rounds").q;
        for (reading, family, held) in rows {
            let ends = held.split(", ").map(|text| {
                let (lo, hi) = text.split_once("..").expect("an interval");
                let (lo, hi) = (n(lo).to_big(), n(hi).to_big());
                Ends { lo, hi }
            });
            let ends: Vec<Ends> = ends.collect();
            let law = Law { reading, family };
            let all = law.extremes(&ends).expect("extremes").expect("a hull");
            let mut all: Vec<Num> = all.iter().map(of).collect();
            all.sort_by(|a, b| a.compare(b).expect("an order"));
            let (least, most) = (all.first().expect("one"), all.last().expect("one"));
            let mut grid: Vec<Vec<BigRat>> = vec![Vec::new()];
            for (which, one) in ends.iter().enumerate() {
                let is_count = reading == Pmf
                    && (which.checked_add(1) == Some(ends.len())
                        || (family, which) == (Binomial, 0)
                        || (family, which) == (Negbin, 1));
                let points = if is_count {
                    super::every_whole(one).expect("a few")
                } else {
                    points(one)
                };
                grid = super::crossed(&grid, &points);
            }
            for row in grid {
                let (y, params) = row.split_last().expect("a point");
                let v = of(&law.at(params, y).expect("a value"));
                let under = v.compare(least).expect("an order").is_lt();
                let over = v.compare(most).expect("an order").is_gt();
                assert!(!under && !over, "{family:?} {held}: {v:?} at {row:?}");
            }
        }
    }

    #[test]
    fn some_intervals_have_no_hull() {
        // L §7.3: a parameter that may be invalid, or a density with no greatest value, holds
        // nothing
        let unbounded = [
            (Cdf, Normal, "0, 0..1, 1"),
            (Cdf, Uniform, "0..2, 1..3, 1"),
            (Cdf, Binomial, "2, 0.5..1.1, 1"),
            (Cdf, Negbin, "2, 0..1.5, 1"),
            (Cdf, Binomial, "-1..2, 0.5, 1"),
            (Pdf, Gamma, "0.5, 1, 0..1"),
            (Pdf, Gamma, "0.5..2, 1, 0"),
            (Pdf, Gamma, "0.5..2, 1..2, -1..1"),
            (Pdf, Gamma, "0.5, 1..2, 0..1"),
        ];
        for (reading, family, held) in unbounded {
            let got = hull(reading, family, held);
            assert_eq!(got, Ok(None), "{reading:?} {family:?} {held}");
        }
        // too many sizes to take each
        let not_built = [
            (Pmf, Negbin, "2, 1..1000000, 1"),
            (Pmf, Negbin, "2..3, 1..12000, 1"),
        ];
        for (reading, family, held) in not_built {
            let got = hull(reading, family, held);
            let stopped = matches!(got, Err(NumError::NotBuilt(_)));
            assert!(stopped, "{reading:?} {family:?} {held}");
        }
        let past = Ends {
            lo: BigRat::integer(Big::zero()),
            hi: BigRat::integer(Big::from_u128(1)),
        };
        let law = Law {
            reading: Cdf,
            family: Normal,
        };
        assert_eq!(law.extremes(&[]), Err(NumError::Invariant), "no argument");
        let short = law.extremes(&[past]);
        assert_eq!(short, Err(NumError::Invariant), "no parameter");
    }
}
