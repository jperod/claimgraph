//! What the graph says: the middle case, the range from random draws, and which assumption could break it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::curves::{RANGE_EDGE, Stream, normal_share_below};
use crate::evaluate::{Evaluator, Table, Unsolved};
use crate::model::*;
use crate::program::{self, Input, Program, Rule, limits, middle, outside_limits};
use crate::solver::find_zero;

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Options {
    pub draws: usize,
    pub seed: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Results {
    pub cases: Vec<CaseWeight>,
    pub metrics: BTreeMap<String, MetricResult>,
    pub decision: Option<DecisionResult>,
    /// Assumptions that can leave the decision without an answer come first, then the largest swings.
    pub break_test: Vec<BreakTest>,
    pub draws: usize,
    pub seed: u64,
    /// Metrics whose goal seek found no answer in some cases or draws. Those use the nearest bound instead.
    pub unsolved: BTreeMap<String, UnsolvedCount>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct UnsolvedCount {
    /// Names of the cases that have no answer with every assumption at its middle.
    pub cases: Vec<String>,
    pub draws: usize,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CaseWeight {
    pub id: String,
    pub name: String,
    pub weight: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MetricResult {
    /// What the latest period is. Earlier periods can differ: past sales are facts, future sales forecasts.
    pub kind: ClaimKind,
    /// Metrics that this one is calculated from.
    pub inputs: Vec<String>,
    /// True when its own formula takes the weighted average over cases.
    pub averages_over_cases: bool,
    pub periods: Vec<PeriodResult>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PeriodResult {
    pub period: Period,
    pub kind: ClaimKind,
    /// The value in the main case with every assumption at its middle, in the metric's unit.
    pub value: f64,
    /// The same for every case, when the cases differ.
    pub by_case: Option<Vec<f64>>,
    /// From random draws. Absent when the value is certain, or is an average over cases.
    pub spread: Option<Spread>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Spread {
    pub percentile_5: f64,
    pub percentile_10: f64,
    pub percentile_50: f64,
    pub percentile_90: f64,
    pub percentile_95: f64,
    pub average: f64,
    /// Share of draws in equal steps from percentile 1 to 99. Absent for yes/no values.
    pub histogram: Option<Histogram>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Histogram {
    pub from: f64,
    pub to: f64,
    pub shares: Vec<f64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DecisionResult {
    pub metric: String,
    pub value: f64,
    pub above: f64,
    pub is_above: bool,
}

/// What the decision becomes when a single assumption is wrong and everything else is right.
#[derive(Debug, Serialize, Deserialize)]
pub struct BreakTest {
    /// A metric, or an event.
    pub id: String,
    pub is_event: bool,
    /// Which of the metric's periods was tested. Absent for an event.
    pub period: Option<Period>,
    pub low: f64,
    pub middle: f64,
    pub high: f64,
    /// Absent when the decision has no answer there, because a goal seek fails or a formula is undefined.
    pub decision_at_low: Option<f64>,
    pub decision_at_high: Option<f64>,
    /// The largest difference between the decisions at low, middle and high.
    pub swing: f64,
    /// Also true when the decision has no answer at one of the ends.
    pub flips_answer: bool,
    /// The value at which the answer changes, when it lies within four standard deviations.
    pub break_even_value: Option<f64>,
    pub chance_beyond_break_even: Option<f64>,
}

const BLOCK: usize = 1024;
const HISTOGRAM_STEPS: usize = 32;
/// Far more than the rounding when a value changes its unit, and far less than anybody can mean.
const ROUNDING: f64 = 1e-12;
/// Every draw of every number that varies is kept, at 8 bytes each. This many take 1 GB.
const MOST_VALUES: u64 = 125_000_000;

pub fn calculate(graph: &Graph, options: Options) -> Result<Results, Vec<Problem>> {
    let program = program::compile(graph)?;
    let analysis = Analysis { graph, program: &program };
    let weights = program::case_weights(graph, None);
    let (table, unsolved_middle) =
        analysis.middle_runs(&[Run { weights: weights.clone(), moved: None }], &program.order);
    analysis.require_an_answer(&table, &unsolved_middle)?;
    let samples = analysis.draw(&weights, options, &table)?;
    let mut metrics = BTreeMap::new();
    let mut problems = Vec::new();
    for (number, node) in program.nodes.iter().enumerate() {
        let metric = &graph.metrics[node.metric];
        let scale = program.units[node.metric].scale;
        let values: Vec<f64> = table.column(number).iter().map(|value| value / scale).collect();
        let cases_differ = !node.spans_cases && values.iter().any(|value| *value != values[0]);
        let spread = samples.of(number).map(|draws| spread(draws, scale));
        if let Some(None) = spread {
            problems.push(Problem::new(
                "no_finite_result",
                &metric.id,
                "some random draws divide by zero or leave a function's range",
                "Limit the metric behind it with lowest and highest, or use max() in the formula.",
            ));
        }
        let kind = graph.claims[node.claim].kind;
        let entry = metrics.entry(metric.id.clone()).or_insert_with(|| MetricResult {
            kind,
            inputs: Vec::new(),
            averages_over_cases: false,
            periods: Vec::new(),
        });
        for input in &node.inputs {
            let id = &graph.metrics[program.nodes[*input].metric].id;
            if *id != metric.id && !entry.inputs.contains(id) {
                entry.inputs.push(id.clone());
            }
        }
        // Nodes arrive in time order.
        entry.kind = kind;
        entry.averages_over_cases |= node.averages_over_cases();
        entry.periods.push(PeriodResult {
            period: node.period.clone(),
            kind,
            value: values[program.main_case],
            by_case: cases_differ.then_some(values),
            spread: spread.flatten(),
        });
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let mut unsolved = BTreeMap::<String, UnsolvedCount>::new();
    let id = |found: &Unsolved| graph.metrics[program.nodes[found.node].metric].id.clone();
    for found in &unsolved_middle {
        let cases = &mut unsolved.entry(id(found)).or_default().cases;
        let name = &graph.cases[found.lane].name;
        // A metric can have the same trouble in several periods.
        if !cases.contains(name) {
            cases.push(name.clone());
        }
    }
    // A metric can have the same trouble in several periods of one draw.
    let in_draws: BTreeSet<_> = samples.unsolved.iter().map(|found| (id(found), found.lane)).collect();
    for (metric, _) in in_draws {
        unsolved.entry(metric).or_default().draws += 1;
    }
    let cases = graph.cases.iter().zip(&weights).map(|(case, weight)| CaseWeight {
        id: case.id.clone(),
        name: case.name.clone(),
        weight: *weight,
    });
    Ok(Results {
        cases: cases.collect(),
        metrics,
        decision: analysis.decision(&table, 0),
        break_test: analysis.break_test(&weights),
        draws: options.draws,
        seed: options.seed,
        unsolved,
    })
}

/// How far a value is above the line of the decision. 7 percent is not above 7 percent, although 7 x 0.01 / 0.01 is
/// 7.000000000000001 for a computer.
fn margin(value: f64, line: f64) -> f64 {
    let gap = value - line;
    if gap.abs() <= ROUNDING * value.abs().max(line.abs()) { 0.0 } else { gap }
}

struct Analysis<'a> {
    graph: &'a Graph,
    program: &'a Program,
}

struct Samples {
    draws: usize,
    /// Where each node's draws start, for nodes that vary.
    place: Vec<Option<usize>>,
    values: Vec<f64>,
    /// Their lanes are the numbers of the draws.
    unsolved: Vec<Unsolved>,
}

impl Samples {
    fn of(&self, node: usize) -> Option<&[f64]> {
        self.place[node].map(|place| &self.values[place * self.draws..][..self.draws])
    }
}

/// One calculation of every case with all assumptions at their middle, except one that can be moved.
struct Run {
    weights: Vec<f64>,
    /// An input and its new place: standard deviations for a range, the probability of "yes" for a yes/no assumption.
    moved: Option<(usize, f64)>,
}

/// An assumption or event of the break test. Its places are standard deviations for a range. A probability is at 0,
/// "certainly no" at -1 and "certainly yes" at 1.
struct Tested<'a> {
    id: &'a str,
    period: Option<&'a Period>,
    is_range: bool,
    /// What the assumption is at a place.
    value: Box<dyn Fn(f64) -> f64 + 'a>,
    /// The calculation with the assumption at a place.
    run: Box<dyn Fn(f64) -> Run + 'a>,
}

impl Tested<'_> {
    /// Places of low and high.
    fn edge(&self) -> f64 {
        if self.is_range { RANGE_EDGE } else { 1.0 }
    }

    /// The places searched for a different answer: this many equal steps to each side.
    const STEPS: usize = 8;

    fn step(&self, number: usize) -> f64 {
        let reach = if self.is_range { 4.0 } else { 1.0 };
        reach * number as f64 / Self::STEPS as f64
    }
}

impl Analysis<'_> {
    /// Calculates several runs side by side. The lanes are the cases of the first run, then those of the second, and
    /// so on.
    fn middle_runs(&self, runs: &[Run], order: &[usize]) -> (Table, Vec<Unsolved>) {
        let cases = runs[0].weights.len();
        let mut table = Table::new(self.program.nodes.len(), runs.len() * cases);
        for (number, node) in self.program.nodes.iter().enumerate() {
            let Rule::Input(inputs) = &node.rule else { continue };
            let middles: Vec<f64> = inputs.iter().map(middle).collect();
            for (values, run) in table.column_mut(number).chunks_exact_mut(cases).zip(runs) {
                values.copy_from_slice(&middles);
                let Some((_, place)) = run.moved.filter(|(target, _)| *target == number) else { continue };
                for (value, input) in values.iter_mut().zip(inputs) {
                    match input {
                        Input::Curve(curve) => *value = self.within_limits(node.metric, curve.at(place)),
                        Input::Chance(_) => *value = place,
                        Input::Fixed(_) => {}
                    }
                }
            }
        }
        let weights: Vec<f64> = runs.iter().flat_map(|run| &run.weights).copied().collect();
        let mut evaluator = Evaluator::new(self.program, &weights, cases, weights.len());
        evaluator.run(order, &mut table);
        (table, evaluator.unsolved)
    }

    /// The decision in every run, or NaN where it has no answer.
    fn decisions(&self, runs: &[Run], order: &[usize]) -> Vec<f64> {
        let cases = self.graph.cases.len().max(1);
        let block = |runs: &[Run]| {
            let (table, unsolved) = self.middle_runs(runs, order);
            let mut decisions: Vec<f64> = (0..runs.len())
                .map(|run| self.decision(&table, run * cases).map_or(f64::NAN, |decision| decision.value))
                .collect();
            for found in unsolved {
                decisions[found.lane / cases] = f64::NAN;
            }
            decisions
        };
        runs.chunks((BLOCK / cases).max(1)).flat_map(block).collect()
    }

    fn within_limits(&self, metric: usize, value: f64) -> f64 {
        let (low, high) = limits(&self.graph.metrics[metric], self.program.units[metric].scale);
        value.clamp(low, high)
    }

    /// Every value must be a number, and the goal seeks behind the decision must have an answer.
    fn require_an_answer(&self, table: &Table, unsolved: &[Unsolved]) -> Result<(), Vec<Problem>> {
        let name = |number: usize| self.program.nodes[number].label(self.graph);
        let is_broken = |node: &usize| table.column(*node).iter().any(|value| !value.is_finite());
        // The first one in calculation order caused all the others.
        if let Some(broken) = self.program.order.iter().find(|node| is_broken(node)) {
            return Err(vec![Problem::new(
                "no_finite_result",
                name(*broken),
                "the formula divides by zero or leaves a function's range",
                "Check its inputs, or guard the formula with max().",
            )]);
        }
        for &number in &self.program.order {
            let node = &self.program.nodes[number];
            let (metric, unit) = (&self.graph.metrics[node.metric], &self.program.units[node.metric]);
            let values = table.column(number).iter().copied();
            if let Some(problem) = outside_limits(metric, unit.scale, values) {
                let fix = "Correct its inputs or formula, or the limits if they are wrong.";
                return Err(vec![Problem::new("outside_limits", name(number), problem, fix)]);
            }
        }
        // Without cases there is no other value to show for the metric, so it needs an answer too.
        let leads_to_decision = self.leads_to_decision();
        let needs_answer = |found: &&Unsolved| self.graph.cases.is_empty() || leads_to_decision[found.node];
        match unsolved.iter().find(needs_answer) {
            Some(found) => Err(vec![Problem::new(
                "no_finite_result",
                name(found.node),
                "goal_seek finds no answer between its bounds",
                "Choose bounds with the target below the goal at one and above it at the other.",
            )]),
            None => Ok(()),
        }
    }

    /// Draws every uncertain input and calculates the graph once per draw. Refuses more draws than fit into memory.
    fn draw(&self, weights: &[f64], options: Options, middle_run: &Table) -> Result<Samples, Vec<Problem>> {
        let nodes = &self.program.nodes;
        let mut varies = vec![false; nodes.len()];
        for &number in &self.program.order {
            varies[number] = match &nodes[number].rule {
                Rule::Input(inputs) => {
                    inputs.iter().any(|input| !matches!(input, Input::Fixed(_)) || *input != inputs[0])
                }
                Rule::Formula(_) => {
                    !nodes[number].spans_cases && nodes[number].inputs.iter().any(|i| varies[*i])
                }
            };
        }
        let mut count = 0;
        let place: Vec<Option<usize>> = varies
            .iter()
            .map(|varies| {
                count += usize::from(*varies);
                varies.then_some(count - 1)
            })
            .collect();
        // In the browser a `usize` has 32 bits, which this product can exceed.
        let values = count as u64 * options.draws as u64;
        if values > MOST_VALUES {
            let gigabytes = values as f64 * 8.0 / 1e9;
            return Err(vec![Problem::new(
                "too_many_draws",
                "graph",
                format!("{} draws of {count} numbers would need {gigabytes:.1} GB of memory", options.draws),
                format!("Use at most {} draws.", MOST_VALUES / count as u64),
            )]);
        }
        let mut samples = Samples {
            draws: options.draws,
            place,
            values: vec![0.0; count * options.draws],
            unsolved: Vec::new(),
        };
        // Averages over cases are skipped, because a draw belongs to a single case.
        let order: Vec<usize> =
            self.program.order.iter().copied().filter(|node| !nodes[*node].spans_cases).collect();
        let sources = RandomSources::new(self.graph, self.program, options.seed);
        // Case 1 gets the first draws, case 2 the next, and so on. Exact shares are less noisy than random ones.
        let mut last_draw = 0.0;
        let ends: Vec<usize> = weights
            .iter()
            .map(|weight| {
                last_draw += weight * options.draws as f64;
                libm::round(last_draw) as usize
            })
            .collect();
        for start in (0..options.draws).step_by(BLOCK) {
            let lanes = BLOCK.min(options.draws - start);
            let case_of =
                |lane: usize| ends.iter().position(|end| start + lane < *end).unwrap_or(ends.len() - 1);
            let cases: Vec<usize> = (0..lanes).map(case_of).collect();
            let mut table = Table::new(nodes.len(), lanes);
            let causes = sources.causes(start, lanes);
            for (number, node) in nodes.iter().enumerate() {
                let Rule::Input(inputs) = &node.rule else { continue };
                let column = table.column_mut(number);
                if !varies[number] {
                    column.fill(middle_run.column(number)[0]);
                    continue;
                }
                for (lane, value) in column.iter_mut().enumerate() {
                    let index = (start + lane) as u64;
                    let z = || {
                        let shared: f64 =
                            node.causes.iter().map(|(cause, by)| by * causes[*cause][lane]).sum();
                        shared + node.own_strength * sources.own[number].normal(index)
                    };
                    *value = match &inputs[cases[lane]] {
                        Input::Fixed(value) => *value,
                        // A cause with a positive strength makes "yes" more likely.
                        Input::Chance(chance) => f64::from(u8::from(normal_share_below(-z()) < *chance)),
                        Input::Curve(curve) => self.within_limits(node.metric, curve.at(z())),
                    };
                }
            }
            let mut evaluator = Evaluator::new(self.program, &[], lanes, lanes);
            evaluator.run(&order, &mut table);
            let in_block = evaluator.unsolved.iter();
            samples
                .unsolved
                .extend(in_block.map(|found| Unsolved { node: found.node, lane: start + found.lane }));
            for (number, place) in samples.place.iter().enumerate() {
                if let Some(place) = place {
                    samples.values[place * options.draws + start..][..lanes]
                        .copy_from_slice(table.column(number));
                }
            }
        }
        Ok(samples)
    }

    /// The decision in the run whose lanes start at `first_lane`.
    fn decision(&self, table: &Table, first_lane: usize) -> Option<DecisionResult> {
        let decision = self.graph.decision.as_ref()?;
        let node = self.program.decision?;
        let scale = self.program.units[self.program.nodes[node].metric].scale;
        let value = table.column(node)[first_lane + self.program.main_case] / scale;
        Some(DecisionResult {
            metric: decision.metric.clone(),
            value,
            above: decision.above,
            is_above: margin(value, decision.above) > 0.0,
        })
    }

    /// Moves one assumption or event at a time and looks at the decision.
    fn break_test(&self, weights: &[f64]) -> Vec<BreakTest> {
        if self.program.decision.is_none() {
            return Vec::new();
        }
        let leads_to_decision = self.leads_to_decision();
        let order: Vec<usize> =
            self.program.order.iter().copied().filter(|node| leads_to_decision[*node]).collect();
        let tested = self.tested(weights, &leads_to_decision);

        // The middle, low and high, and then every step to both sides.
        let places = |one: &Tested| {
            let steps = (1..=Tested::STEPS).flat_map(|step| [-one.step(step), one.step(step)]);
            [0.0, -one.edge(), one.edge()].into_iter().chain(steps).collect::<Vec<f64>>()
        };
        let runs: Vec<Run> = tested.iter().flat_map(|one| places(one).into_iter().map(&one.run)).collect();
        let decisions = self.decisions(&runs, &order);
        let decisions: Vec<&[f64]> = decisions.chunks(3 + 2 * Tested::STEPS).collect();
        let crossings = self.nearest_crossings(&tested, &decisions, &order);

        let mut tests: Vec<BreakTest> = tested
            .iter()
            .zip(&decisions)
            .zip(crossings)
            .map(|((one, decisions), crossing)| self.test(one, decisions, crossing))
            .collect();
        let has_answers = |test: &BreakTest| test.decision_at_low.and(test.decision_at_high).is_some();
        tests.sort_by(|a, b| has_answers(a).cmp(&has_answers(b)).then(b.swing.total_cmp(&a.swing)));
        tests
    }

    /// Every uncertain input and event behind the decision.
    fn tested<'a>(&'a self, weights: &'a [f64], leads_to_decision: &[bool]) -> Vec<Tested<'a>> {
        let probability_at =
            |stated: f64, place: f64| stated + place * if place < 0.0 { stated } else { 1.0 - stated };
        let mut tested = Vec::new();
        for (number, node) in self.program.nodes.iter().enumerate().filter(|(n, _)| leads_to_decision[*n]) {
            let Rule::Input(inputs) = &node.rule else { continue };
            // An assumption that is certain in the main case can still be uncertain in another.
            let is_uncertain = |input: &&Input| !matches!(input, Input::Fixed(_));
            let main = &inputs[self.program.main_case];
            let Some(input) = std::iter::once(main).chain(inputs).find(is_uncertain) else { continue };
            let move_to = move |place| Run { weights: weights.to_vec(), moved: Some((number, place)) };
            let (id, period) = (self.graph.metrics[node.metric].id.as_str(), Some(&node.period));
            tested.push(match input {
                Input::Curve(curve) => {
                    let scale = self.program.units[node.metric].scale;
                    let value = move |z| self.within_limits(node.metric, curve.at(z)) / scale;
                    Tested { id, period, is_range: true, value: Box::new(value), run: Box::new(move_to) }
                }
                Input::Chance(stated) | Input::Fixed(stated) => {
                    let value = move |place| probability_at(*stated, place);
                    let run = move |place| move_to(value(place));
                    Tested { id, period, is_range: false, value: Box::new(value), run: Box::new(run) }
                }
            });
        }
        for event in &self.graph.events {
            let value = move |place| probability_at(event.probability, place);
            let run = move |place| {
                let weights = program::case_weights(self.graph, Some((&event.id, value(place))));
                Run { weights, moved: None }
            };
            let (value, run) = (Box::new(value), Box::new(run));
            tested.push(Tested { id: &event.id, period: None, is_range: false, value, run });
        }
        tested
    }

    /// `decisions` starts with those at the middle, low and high.
    fn test(&self, one: &Tested, decisions: &[f64], crossing: Option<f64>) -> BreakTest {
        let [low, middle, high] = [-one.edge(), 0.0, one.edge()].map(&one.value);
        let [at_middle, at_low, at_high] = [decisions[0], decisions[1], decisions[2]];
        let found = [at_low, at_high].into_iter().filter(|decision| decision.is_finite());
        let (smallest, largest) =
            found.fold((at_middle, at_middle), |(small, large), next| (small.min(next), large.max(next)));
        let differs =
            |there: f64| !there.is_finite() || self.is_above_limit(there) != self.is_above_limit(at_middle);
        BreakTest {
            id: one.id.into(),
            is_event: one.period.is_none(),
            period: one.period.cloned(),
            low,
            middle,
            high,
            decision_at_low: at_low.is_finite().then_some(at_low),
            decision_at_high: at_high.is_finite().then_some(at_high),
            swing: largest - smallest,
            flips_answer: differs(at_low) || differs(at_high),
            break_even_value: crossing.map(&one.value),
            chance_beyond_break_even: crossing.filter(|_| one.is_range).map(|z| normal_share_below(-z.abs())),
        }
    }

    fn is_above_limit(&self, value: f64) -> bool {
        self.graph.decision.as_ref().is_some_and(|decision| margin(value, decision.above) > 0.0)
    }

    /// For everything tested, the place closest to the middle where the answer changes.
    fn nearest_crossings(
        &self,
        tested: &[Tested],
        decisions: &[&[f64]],
        order: &[usize],
    ) -> Vec<Option<f64>> {
        let above = self.graph.decision.as_ref().map_or(0.0, |decision| decision.above);
        // The steps between which the answer changes: what is tested, the two places, and their margins.
        let mut between: Vec<(usize, [f64; 2], [f64; 2])> = Vec::new();
        for (number, (one, decisions)) in tested.iter().zip(decisions).enumerate() {
            let margin_at = |step: usize, side: usize| match step {
                0 => margin(decisions[0], above),
                _ => margin(decisions[3 + 2 * (step - 1) + side], above),
            };
            let crossing = |step: usize, side: usize| {
                let (inner, outer) = (margin_at(step - 1, side), margin_at(step, side));
                let crosses = inner.is_finite() && outer.is_finite() && (outer > 0.0) != (inner > 0.0);
                let places = [one.step(step - 1), one.step(step)];
                crosses.then_some(match side {
                    0 => (number, [-places[1], -places[0]], [outer, inner]),
                    _ => (number, places, [inner, outer]),
                })
            };
            let nearest = (1..=Tested::STEPS)
                .map(|step| [crossing(step, 0), crossing(step, 1)])
                .find(|sides| sides.iter().any(Option::is_some));
            between.extend(nearest.into_iter().flatten().flatten());
        }
        let ends = |end: usize| between.iter().map(|(_, places, _)| places[end]).collect::<Vec<f64>>();
        let margins = |end: usize| between.iter().map(|(_, _, margins)| margins[end]).collect::<Vec<f64>>();
        let search = |tried: &[f64]| {
            let runs: Vec<Run> = between
                .iter()
                .zip(tried)
                .map(|((number, ..), place)| (tested[*number].run)(*place))
                .collect();
            self.decisions(&runs, order).into_iter().map(|decision| decision - above).collect()
        };
        let (found, _) = find_zero(ends(0), ends(1), margins(0), margins(1), search);
        let mut nearest: Vec<Option<f64>> = vec![None; tested.len()];
        for ((number, ..), place) in between.iter().zip(found) {
            let closest = &mut nearest[*number];
            *closest = closest.filter(|other| other.abs() < place.abs()).or(Some(place));
        }
        nearest
    }

    fn leads_to_decision(&self) -> Vec<bool> {
        let decision = self.program.decision.as_slice();
        program::leading_to(&self.program.nodes, &self.program.order, decision)
    }
}

/// The random numbers behind the draws.
struct RandomSources<'a> {
    program: &'a Program,
    causes: Vec<Stream>,
    own: Vec<Stream>,
}

impl<'a> RandomSources<'a> {
    fn new(graph: &Graph, program: &'a Program, seed: u64) -> Self {
        let cause = |cause: &Cause| Stream::new(seed, &format!("cause {}", cause.id));
        let own = program.nodes.iter().map(|node| {
            let name = format!("{} {}", graph.metrics[node.metric].id, node.period.label());
            Stream::new(seed, &name)
        });
        Self { program, causes: graph.causes.iter().map(cause).collect(), own: own.collect() }
    }

    /// The value of every shared cause in each lane, with the links between causes applied.
    fn causes(&self, start: usize, lanes: usize) -> Vec<Vec<f64>> {
        let independent: Vec<Vec<f64>> = self
            .causes
            .iter()
            .map(|stream| (0..lanes).map(|lane| stream.normal((start + lane) as u64)).collect())
            .collect();
        let linked = |row: &Vec<f64>| {
            let value = |lane: usize| row.iter().zip(&independent).map(|(by, z)| by * z[lane]).sum();
            (0..lanes).map(value).collect()
        };
        self.program.cause_mix.iter().map(linked).collect()
    }
}

/// Summarises the draws in the metric's unit, or returns nothing if a draw is not a finite number.
fn spread(draws: &[f64], scale: f64) -> Option<Spread> {
    let mut values: Vec<f64> = draws.iter().map(|value| value / scale).collect();
    if values.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let last = values.len() - 1;
    let average = values.iter().sum::<f64>() / values.len() as f64;
    let below = |percent: f64| (percent / 100.0 * last as f64) as usize;
    let mut ranks: Vec<usize> = [1.0, 5.0, 10.0, 50.0, 90.0, 95.0, 99.0]
        .into_iter()
        .flat_map(|percent| [below(percent), (below(percent) + 1).min(last)])
        .chain([0, last])
        .collect();
    ranks.sort_unstable();
    ranks.dedup();
    sort_at(&mut values, 0, &ranks);
    let percentile = |percent: f64| {
        let place = percent / 100.0 * last as f64;
        let below = place as usize;
        let above = (below + 1).min(last);
        values[below] + (values[above] - values[below]) * (place - below as f64)
    };
    let (from, to) = (percentile(1.0), percentile(99.0));
    let is_continuous = values.iter().any(|value| *value != values[0] && *value != values[last]);
    let histogram = (is_continuous && to > from).then(|| {
        let mut shares = vec![0.0; HISTOGRAM_STEPS];
        for value in values.iter().filter(|value| (from..=to).contains(*value)) {
            let step = ((value - from) / (to - from) * HISTOGRAM_STEPS as f64) as usize;
            shares[step.min(HISTOGRAM_STEPS - 1)] += 1.0 / values.len() as f64;
        }
        Histogram { from, to, shares }
    });
    Some(Spread {
        percentile_5: percentile(5.0),
        percentile_10: percentile(10.0),
        percentile_50: percentile(50.0),
        percentile_90: percentile(90.0),
        percentile_95: percentile(95.0),
        average,
        histogram,
    })
}

/// Puts the values at `ranks` where sorting would put them. The rest stays unsorted, which is several times faster.
/// `values` starts at rank `first`, and `ranks` go up.
fn sort_at(values: &mut [f64], first: usize, ranks: &[usize]) {
    let middle = ranks.len() / 2;
    let Some(&rank) = ranks.get(middle) else { return };
    let (below, _, above) = values.select_nth_unstable_by(rank - first, f64::total_cmp);
    sort_at(below, first, &ranks[..middle]);
    sort_at(above, rank + 1, &ranks[middle + 1..]);
}
