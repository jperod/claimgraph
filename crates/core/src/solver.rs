//! Finds where a function crosses zero, for many lanes at once.

/// The answer is as precise as this many halvings of the first interval, about one part in a trillion.
const HALVINGS: i32 = 40;
/// Smooth functions take about ten rounds. Only a function that jumps needs as many as this.
const MOST_ROUNDS: usize = 3 * HALVINGS as usize;

#[derive(Clone, Copy)]
struct Point {
    place: f64,
    gap: f64,
}

/// The search in one lane. The answer is between `newest` and `opposite`, whose gaps have different signs.
struct Search {
    newest: Point,
    opposite: Point,
    /// The point that `newest` replaced as an end of the interval.
    dropped: Point,
    precision: f64,
}

impl Search {
    fn is_done(&self) -> bool {
        self.newest.gap == 0.0
            || self.opposite.gap == 0.0
            || (self.newest.place - self.opposite.place).abs() <= 2.0 * self.precision
    }

    fn next_place(&self) -> f64 {
        let (a, b, c) = (self.newest, self.opposite, self.dropped);
        let width = b.place - a.place;
        let smallest_step = self.precision / width.abs();
        // How far to go from `newest` towards `opposite`.
        let part = self.part_from_curve(a, b, c).unwrap_or(0.5).clamp(smallest_step, 1.0 - smallest_step);
        a.place + part * width
    }

    /// Follows the curve through the last three points, if they are close enough to one for that to be safe.
    fn part_from_curve(&self, a: Point, b: Point, c: Point) -> Option<f64> {
        let place = (a.place - b.place) / (c.place - b.place);
        let gap = (a.gap - b.gap) / (c.gap - b.gap);
        let is_safe = gap * gap < place && (1.0 - gap) * (1.0 - gap) < 1.0 - place;
        is_safe.then_some(
            a.gap / (b.gap - a.gap) * c.gap / (b.gap - c.gap)
                + (c.place - a.place) / (b.place - a.place) * a.gap / (c.gap - a.gap) * b.gap
                    / (c.gap - b.gap),
        )
    }

    fn add(&mut self, found: Point) {
        if found.gap * self.newest.gap > 0.0 {
            self.dropped = self.newest;
        } else {
            self.dropped = self.opposite;
            self.opposite = self.newest;
        }
        self.newest = found;
    }

    /// The gaps on both sides of the answer. An exact answer has none.
    fn gaps(&self) -> [f64; 2] {
        let gaps = [self.newest.gap, self.opposite.gap];
        if gaps.contains(&0.0) { [0.0; 2] } else { gaps }
    }

    fn closest(&self) -> f64 {
        let is_newest = self.newest.gap.abs() <= self.opposite.gap.abs();
        if is_newest { self.newest.place } else { self.opposite.place }
    }
}

/// Searches between `low` and `high` in every lane. The gaps at the two ends must have different signs; a lane with
/// `low` equal to `high` is left alone.
///
/// Returns the answers, and the gaps on both sides of each. Those are close to zero, unless the function jumps there.
///
/// This is Chandrupatla's method (1997). It follows the curve through the last three points, and halves the interval
/// where that isn't safe.
pub fn find_zero(
    low: Vec<f64>,
    high: Vec<f64>,
    gap_low: Vec<f64>,
    gap_high: Vec<f64>,
    mut gap: impl FnMut(&[f64]) -> Vec<f64>,
) -> (Vec<f64>, Vec<[f64; 2]>) {
    let ends = |places: Vec<f64>, gaps: Vec<f64>| {
        places.into_iter().zip(gaps).map(|(place, gap)| Point { place, gap }).collect::<Vec<Point>>()
    };
    let mut lanes: Vec<Search> = ends(low, gap_low)
        .into_iter()
        .zip(ends(high, gap_high))
        .map(|(low, high)| Search {
            newest: high,
            opposite: low,
            dropped: high,
            precision: (high.place - low.place) / libm::exp2(f64::from(HALVINGS)),
        })
        .collect();
    for _ in 0..MOST_ROUNDS {
        if lanes.iter().all(Search::is_done) {
            break;
        }
        let place = |lane: &Search| if lane.is_done() { lane.closest() } else { lane.next_place() };
        let tried: Vec<f64> = lanes.iter().map(place).collect();
        for ((lane, place), gap) in lanes.iter_mut().zip(&tried).zip(gap(&tried)) {
            if !lane.is_done() {
                lane.add(Point { place: *place, gap });
            }
        }
    }
    lanes.iter().map(|lane| (lane.closest(), lane.gaps())).unzip()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Searches from 0 to 2 in one lane per function. Returns the answers, their gaps, and the number of rounds.
    fn search(functions: &[&dyn Fn(f64) -> f64]) -> (Vec<f64>, Vec<[f64; 2]>, i32) {
        let all = |x: f64| functions.iter().map(|f| f(x)).collect::<Vec<_>>();
        let (low, high) = (vec![0.0; functions.len()], vec![2.0; functions.len()]);
        let mut rounds = 0;
        let (found, gaps) = find_zero(low, high, all(0.0), all(2.0), |tried| {
            rounds += 1;
            functions.iter().zip(tried).map(|(f, x)| f(*x)).collect()
        });
        (found, gaps, rounds)
    }

    #[test]
    fn solves_every_lane_in_few_rounds() {
        // The last one is flat and then very steep.
        let (found, gaps, rounds) =
            search(&[&|x| x * x * x - 2.0, &|x| x - 0.25, &|x| 1.0 / (0.01 + x) - 9.0, &|x| {
                libm::exp(20.0 * x) - 1e10
            }]);
        let answers = [libm::cbrt(2.0), 0.25, 1.0 / 9.0 - 0.01, libm::log(1e10) / 20.0];
        for (found, answer) in found.iter().zip(answers) {
            assert!((found - answer).abs() < 1e-11, "{found} instead of {answer}");
        }
        assert!(gaps[..3].iter().flatten().all(|gap| gap.abs() < 1e-9), "{gaps:?}");
        assert!(rounds <= HALVINGS / 2, "{rounds} rounds");
    }

    #[test]
    fn an_answer_at_the_end_of_the_interval_is_exact() {
        let (found, gaps, _) = search(&[&|x| x, &|x| 2.0 - x]);
        assert_eq!((found, gaps), (vec![0.0, 2.0], vec![[0.0; 2]; 2]));
    }

    #[test]
    fn a_jump_keeps_its_gaps() {
        let (found, gaps, rounds) = search(&[&|x| if x < 0.7 { -1.0 } else { 3.0 }]);
        assert!((found[0] - 0.7).abs() < 1e-11, "{found:?}");
        assert_eq!(gaps[0].map(f64::abs).iter().sum::<f64>(), 4.0);
        assert!(rounds < MOST_ROUNDS as i32, "{rounds} rounds");
    }
}
