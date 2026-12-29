//! Turns a graph into a list of calculations, or into the list of reasons it is rejected.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::curves::{Curve, RANGE_EDGE};
use crate::formula::{self, At, Expression, Function, Operator};
use crate::model::*;
use crate::units::{self, Dimensions, Unit};

/// One number to know or calculate: one metric in one period.
#[derive(Debug)]
pub struct Node {
    pub metric: usize,
    pub period: Period,
    /// Position on the timeline, when the period is on it.
    pub index: Option<i32>,
    pub claim: usize,
    pub rule: Rule,
    /// Direct inputs, as node numbers.
    pub inputs: Vec<usize>,
    /// True when the value averages over cases, so it is the same in every case and has no range of its own.
    pub spans_cases: bool,
    /// The assumption that makes the value differ by case, if one does.
    pub differs_by: Option<usize>,
    /// Strength of each shared cause, and what is left for the assumption's own chance.
    pub causes: Vec<(usize, f64)>,
    pub own_strength: f64,
}

impl Node {
    /// What messages call it, such as "sales (2030-12-31)".
    pub fn label(&self, graph: &Graph) -> String {
        label(&graph.metrics[self.metric].id, &self.period)
    }

    pub fn averages_over_cases(&self) -> bool {
        matches!(&self.rule, Rule::Formula(steps) if steps.iter().any(|s| matches!(s, Step::AcrossCases)))
    }
}

fn label(metric: &str, period: &Period) -> String {
    format!("{metric} ({})", period.label())
}

#[derive(Debug)]
pub enum Rule {
    /// One entry per case.
    Input(Vec<Input>),
    Formula(Vec<Step>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Fixed(f64),
    Curve(Curve),
    /// Yes (1) with this probability, otherwise no (0).
    Chance(f64),
}

/// Formulas run on a stack: each step takes its values from the top and leaves its result there.
#[derive(Debug)]
pub enum Step {
    Number(f64),
    Load(usize),
    Negate,
    Binary(Operator),
    /// A function and how many values it takes.
    Call(Function, usize),
    AcrossCases,
    GoalSeek(Box<GoalSeek>),
}

#[derive(Debug)]
pub struct GoalSeek {
    pub change: usize,
    pub target: usize,
    pub equals: usize,
    pub low: f64,
    pub high: f64,
    /// What must be recalculated when `change` moves, in order.
    pub path: Vec<usize>,
    /// 1, or more when a value in `path` also needs a goal seek.
    pub depth: usize,
}

#[derive(Debug)]
pub struct Program {
    pub nodes: Vec<Node>,
    /// Node numbers, inputs before the formulas that use them.
    pub order: Vec<usize>,
    pub units: Vec<Unit>,
    pub main_case: usize,
    /// Turns independent causes into linked ones (a Cholesky factor).
    pub cause_mix: Vec<Vec<f64>>,
    pub decision: Option<usize>,
}

/// More would take minutes and gigabytes. A large model over ten years takes a few thousand.
const MOST_STEPS: u64 = 2_000_000;

pub fn compile(graph: &Graph) -> Result<Program, Vec<Problem>> {
    let mut compiler = Compiler {
        graph,
        metric_numbers: HashMap::new(),
        units: Vec::new(),
        cells: vec![Vec::new(); graph.metrics.len()],
        places: HashMap::new(),
        nodes: Vec::new(),
        links: Vec::new(),
        problems: Vec::new(),
    };
    compiler.unique_ids();
    compiler.metrics();
    compiler.sources();
    let cause_mix = compiler.causes();
    compiler.cases_and_events();
    compiler.claims();
    compiler.settlements();
    compiler.view();
    let formulas = compiler.formulas();
    // Later steps need complete formulas, so stop here if anything is wrong.
    if !compiler.problems.is_empty() {
        return Err(compiler.problems);
    }
    let order = compiler.order().map_err(|problem| vec![problem])?;
    compiler.steps(formulas, &order);
    let decision = compiler.decision();
    if !compiler.problems.is_empty() {
        return Err(compiler.problems);
    }
    let main_case = graph.main_case.as_ref();
    Ok(Program {
        main_case: graph.cases.iter().position(|case| Some(&case.id) == main_case).unwrap_or(0),
        nodes: compiler.nodes,
        units: compiler.units,
        order,
        cause_mix,
        decision,
    })
}

/// The weight of each case. `answer` replaces an event's probability, to ask "what if the answer is yes?".
pub fn case_weights(graph: &Graph, answer: Option<(&str, f64)>) -> Vec<f64> {
    if graph.cases.is_empty() {
        return vec![1.0];
    }
    let probability = |id: &str| match answer {
        Some((event, probability)) if event == id => probability,
        _ => graph.events.iter().find(|e| e.id == id).map_or(0.0, |e| e.probability),
    };
    let weight = |case: &Case| match &case.weight {
        Weight::Fixed(weight) => *weight,
        Weight::ByAnswer { event, if_yes, if_no } => {
            let yes = probability(event);
            yes * if_yes + (1.0 - yes) * if_no
        }
    };
    graph.cases.iter().map(weight).collect()
}

/// Which nodes `targets` are calculated from, themselves included.
pub fn leading_to(nodes: &[Node], order: &[usize], targets: &[usize]) -> Vec<bool> {
    let mut leads = vec![false; nodes.len()];
    for target in targets {
        leads[*target] = true;
    }
    for &node in order.iter().rev() {
        if leads[node] {
            for input in &nodes[node].inputs {
                leads[*input] = true;
            }
        }
    }
    leads
}

struct Compiler<'a> {
    graph: &'a Graph,
    metric_numbers: HashMap<&'a str, usize>,
    units: Vec<Unit>,
    /// Node numbers of each metric, in time order.
    cells: Vec<Vec<usize>>,
    /// The node of a metric at a place on the timeline.
    places: HashMap<(usize, i32), usize>,
    nodes: Vec<Node>,
    /// Correlations between the causes.
    links: Vec<Vec<f64>>,
    problems: Vec<Problem>,
}

impl<'a> Compiler<'a> {
    fn report(
        &mut self,
        check: &'static str,
        object: impl Into<String>,
        problem: impl Into<String>,
        fix: impl Into<String>,
    ) {
        self.problems.push(Problem::new(check, object, problem, fix));
    }

    fn name(&self, node: usize) -> String {
        self.nodes[node].label(self.graph)
    }

    /// Everything that is looked up by its id. Metrics and events share their ids, because the break test lists both.
    fn unique_ids(&mut self) {
        let graph = self.graph;
        let blocks = graph.view.iter().flat_map(|view| &view.blocks).map(|block| &block.id);
        let changes = graph.cases.iter().flat_map(|case| {
            case.changes.iter().map(move |c| format!("change to '{}' by '{}'", c.metric, case.id))
        });
        let all = (graph.metrics.iter().map(|metric| format!("'{}'", metric.id)))
            .chain(graph.events.iter().map(|event| format!("'{}'", event.id)))
            .chain(graph.cases.iter().map(|case| format!("case '{}'", case.id)))
            .chain(graph.causes.iter().map(|cause| format!("cause '{}'", cause.id)))
            .chain(blocks.map(|id| format!("block '{id}'")))
            .chain(changes);
        let mut seen = HashSet::new();
        for object in all {
            if !seen.insert(object.clone()) {
                self.report("duplicate", object, "it is there twice", "Remove one, or give it its own id.");
            }
        }
    }

    fn metrics(&mut self) {
        let mut names: HashMap<BTreeSet<String>, Vec<&Metric>> = HashMap::new();
        for (number, metric) in self.graph.metrics.iter().enumerate() {
            self.metric_numbers.insert(&metric.id, number);
            let unit = Unit::parse(&metric.unit).unwrap_or_else(|error| {
                self.report("unit_mismatch", &metric.id, error, "Write a unit such as 'USD million'.");
                Unit { scale: 1.0, dimensions: Dimensions::new() }
            });
            let (lowest, highest) = limits(metric, unit.scale);
            if lowest > highest {
                let problem = "no value fits its limits";
                self.report("outside_limits", &metric.id, problem, "Correct lowest, highest or scale.");
            }
            self.units.push(unit);
            if metric.id == "t" {
                let problem = "'t' stands for the period in formulas";
                self.report("unreadable_formula", &metric.id, problem, "Give the metric another id.");
            }
            // What is true of the world is also true for one subject, so the same name there means the same thing.
            let can_be_the_same = |other: &&Metric| {
                other.id != metric.id
                    && (other.scope == metric.scope
                        || [&other.scope, &metric.scope].contains(&&"world".into()))
                    && !metric.distinct_from.contains_key(&other.id)
                    && !other.distinct_from.contains_key(&metric.id)
            };
            let mut reported = BTreeSet::new();
            for text in [&metric.id, &metric.name].into_iter().chain(&metric.aliases) {
                let known = names.entry(words(text)).or_default();
                let found = known.iter().copied().find(can_be_the_same);
                known.push(metric);
                if let Some(other) = found.filter(|other| reported.insert(&other.id)) {
                    self.report(
                        "similar_metric_exists",
                        &metric.id,
                        format!("'{text}' has the same words as metric '{}'", other.id),
                        format!("Use '{}', or say in distinct_from how the two differ.", other.id),
                    );
                }
            }
        }
    }

    fn sources(&mut self) {
        let claims = self.graph.claims.iter().map(|c| (c.id(), &c.sources));
        let events = self.graph.events.iter().map(|e| (e.id.as_str(), &e.sources));
        let cases = self.graph.cases.iter().map(|c| (c.id.as_str(), &c.sources));
        let as_of = &self.graph.as_of;
        for (object, sources) in claims.chain(events).chain(cases) {
            for date in sources.iter().filter_map(|s| s.published_on.as_ref()) {
                if date > as_of {
                    self.report(
                        "source_too_late",
                        object,
                        format!("a source from {date} could not be known on {as_of}"),
                        "Use a source published by then.",
                    );
                }
            }
        }
    }

    /// Checks the links between causes and returns their Cholesky factor.
    fn causes(&mut self) -> Vec<Vec<f64>> {
        self.links = self.correlations();
        let count = self.links.len();
        let mut mix = vec![vec![0.0; count]; count];
        let mut contradicting = false;
        for row in 0..count {
            for column in 0..=row {
                let known: f64 = (0..column).map(|k| mix[row][k] * mix[column][k]).sum();
                let left = self.links[row][column] - known;
                if row == column {
                    contradicting |= left < -1e-9;
                    mix[row][column] = libm::sqrt(left.max(0.0));
                } else if mix[column][column] < 1e-6 {
                    // The causes before this one already fix its value completely, so nothing may be left.
                    contradicting |= left.abs() > 1e-6;
                } else {
                    mix[row][column] = left / mix[column][column];
                }
            }
        }
        if contradicting {
            self.report(
                "impossible_causes",
                "cause_links",
                "the links between the causes contradict each other",
                "Lower the strongest correlations.",
            );
        }
        mix
    }

    fn correlations(&mut self) -> Vec<Vec<f64>> {
        let causes = &self.graph.causes;
        let mut links = vec![vec![0.0; causes.len()]; causes.len()];
        for (i, row) in links.iter_mut().enumerate() {
            row[i] = 1.0;
        }
        let mut linked = HashSet::new();
        for link in &self.graph.cause_links {
            let place = |id: &str| causes.iter().position(|cause| cause.id == id);
            match (place(&link.between.0), place(&link.between.1)) {
                (Some(a), Some(b)) if a != b && link.correlation.abs() <= 1.0 => {
                    if !linked.insert((a.min(b), a.max(b))) {
                        let object = format!("{} and {}", link.between.0, link.between.1);
                        self.report("duplicate", object, "two links join them", "Remove one of the links.");
                    }
                    links[a][b] = link.correlation;
                    links[b][a] = link.correlation;
                }
                _ => self.report(
                    "impossible_causes",
                    format!("{} and {}", link.between.0, link.between.1),
                    "a link needs two different known causes and a correlation from -1 to 1",
                    "Define both causes, or correct the link.",
                ),
            }
        }
        links
    }

    fn cases_and_events(&mut self) {
        for case in &self.graph.cases {
            if let Weight::ByAnswer { event, .. } = &case.weight
                && !self.graph.events.iter().any(|e| &e.id == event)
            {
                self.report(
                    "missing_input",
                    &case.id,
                    format!("its weight depends on event '{event}', which doesn't exist"),
                    "Add the event, or give the case a fixed weight.",
                );
            }
        }
        if let Some(main) = &self.graph.main_case
            && !self.graph.cases.iter().any(|case| &case.id == main)
        {
            self.report("missing_input", main, "the main case doesn't exist", "Name an existing case.");
        }
        let events = self.graph.events.iter().map(|event| (&event.id, vec![event.probability]));
        let cases = self.graph.cases.iter().map(|case| match case.weight {
            Weight::Fixed(weight) => (&case.id, vec![weight]),
            Weight::ByAnswer { if_yes, if_no, .. } => (&case.id, vec![if_yes, if_no]),
        });
        let is_chance = |value: &f64| (0.0..=1.0).contains(value);
        let wrong: Vec<_> = events
            .chain(cases)
            .filter(|(_, values)| !values.iter().all(is_chance))
            .map(|(id, _)| id)
            .collect();
        for id in &wrong {
            let problem = "a probability or weight must be from 0 to 1";
            self.report("outside_limits", *id, problem, "Write 40% as 0.4.");
        }
        if !wrong.is_empty() {
            return;
        }
        // Weights must add up for either answer to every event, not only on average.
        let answers = self.graph.events.iter().flat_map(|event| {
            [(Some((event.id.as_str(), 1.0)), "yes"), (Some((event.id.as_str(), 0.0)), "no")]
        });
        for (answer, word) in std::iter::once((None, "")).chain(answers) {
            let total: f64 = case_weights(self.graph, answer).iter().sum();
            if (total - 1.0).abs() > 1e-6 {
                let when = answer.map_or(String::new(), |(id, _)| format!(" if '{id}' is {word}"));
                self.report(
                    "weights_not_100",
                    "cases",
                    format!("the weights add up to {:.2}%{when}", total * 100.0),
                    "Change the weights so that they add up to 100%.",
                );
            }
        }
    }

    fn claims(&mut self) {
        let mut places: BTreeMap<(usize, Period), Vec<(usize, usize)>> = BTreeMap::new();
        for (number, claim) in self.graph.claims.iter().enumerate() {
            let Some(&metric) = self.metric_numbers.get(claim.metric.as_str()) else {
                self.report(
                    "missing_input",
                    claim.id(),
                    format!("metric '{}' doesn't exist", claim.metric),
                    "Define the metric first, or correct its name.",
                );
                continue;
            };
            let wanted = &self.graph.metrics[metric].unit;
            if claim.unit != *wanted {
                self.report(
                    "unit_mismatch",
                    claim.id(),
                    format!("it is in '{}', but the metric is in '{wanted}'", claim.unit),
                    format!("Convert the value to '{wanted}'."),
                );
            }
            let as_of = &self.graph.as_of;
            let is_observed = matches!(claim.kind, ClaimKind::Fact | ClaimKind::Actual);
            let too_late = claim.period.as_slice().iter().find(|period| period.end > *as_of);
            if let Some(period) = too_late.filter(|_| is_observed) {
                self.report(
                    "fact_too_late",
                    claim.id(),
                    format!("its period ends on {}, so it could not be known on {as_of}", period.end),
                    "Correct the period, or make it an assumption.",
                );
            }
            if claim.probability.is_some() && wanted != "yes/no" {
                let problem = format!("it is a probability, but the metric is in '{wanted}'");
                self.report("unit_mismatch", claim.id(), problem, "Give the metric the unit 'yes/no'.");
            }
            for (position, period) in claim.period.as_slice().iter().enumerate() {
                places.entry((metric, period.clone())).or_default().push((number, position));
            }
        }
        let timeline = self.graph.timeline.as_ref();
        for ((metric, period), claimed) in places {
            let (claim, position) = self.settle(metric, &period, &claimed);
            let index = timeline.and_then(|line| {
                let place = line.periods.iter().position(|p| *p == period)?;
                Some(line.first_index.saturating_add(place as i32))
            });
            if let Some(index) = index {
                self.places.entry((metric, index)).or_insert(self.nodes.len());
            }
            self.cells[metric].push(self.nodes.len());
            let (causes, own_strength) = self.strengths(&self.graph.claims[claim]);
            self.nodes.push(Node {
                metric,
                period,
                index,
                claim,
                rule: Rule::Input(Vec::new()),
                inputs: Vec::new(),
                spans_cases: false,
                differs_by: None,
                causes,
                own_strength,
            });
            let node = self.nodes.len() - 1;
            if self.graph.claims[claim].kind != ClaimKind::Forecast {
                self.input(node, position);
            }
        }
        self.unused_changes();
    }

    /// Picks the claim to use when several cover the same metric and period.
    fn settle(&mut self, metric: usize, period: &Period, claimed: &[(usize, usize)]) -> (usize, usize) {
        let claims = &self.graph.claims;
        // What was observed replaces what was expected; that is not a conflict.
        let mut left: Vec<_> =
            claimed.iter().copied().filter(|(c, _)| claims[*c].kind == ClaimKind::Actual).collect();
        if left.is_empty() {
            left = claimed.to_vec();
        }
        let metric = &self.graph.metrics[metric];
        for settlement in &self.graph.settlements {
            let applies = settlement.metric == metric.id && settlement.period == *period;
            let is_choice = settlement.chosen != settlement.rejected;
            if applies && is_choice && left.iter().any(|(c, _)| claims[*c].id() == settlement.chosen) {
                left.retain(|(c, _)| claims[*c].id() != settlement.rejected);
            }
        }
        if let [only] = left[..] {
            return only;
        }
        let ids: Vec<_> = left.iter().map(|(c, _)| format!("'{}'", claims[*c].id())).collect();
        self.report(
            "conflicting_claims",
            label(&metric.id, period),
            format!("{} claims cover it: {}", ids.len(), ids.join(", ")),
            "Add a Settlement that chooses one and says why. Give each claim its own id first.",
        );
        // The graph is rejected already. Going on with the first claim avoids calling the metric missing as well.
        left[0]
    }

    /// A settlement that fits no two claims would silently do nothing.
    fn settlements(&mut self) {
        for settlement in &self.graph.settlements {
            let covers = |id: &String| {
                self.graph.claims.iter().any(|claim| {
                    claim.id() == id
                        && claim.metric == settlement.metric
                        && claim.period.as_slice().contains(&settlement.period)
                })
            };
            let place = label(&settlement.metric, &settlement.period);
            if settlement.chosen == settlement.rejected {
                self.report(
                    "conflicting_claims",
                    place,
                    format!("its settlement chooses and rejects '{}'", settlement.chosen),
                    "Name two different claims.",
                );
            } else if let Some(id) =
                [&settlement.chosen, &settlement.rejected].into_iter().find(|id| !covers(id))
            {
                self.report(
                    "missing_input",
                    place,
                    format!("its settlement names '{id}', but no claim with that id covers this period"),
                    "Correct the settlement, or remove it.",
                );
            }
        }
    }

    fn strengths(&mut self, claim: &Claim) -> (Vec<(usize, f64)>, f64) {
        let mut causes = Vec::new();
        for (id, strength) in &claim.driven_by {
            match self.graph.causes.iter().position(|cause| &cause.id == id) {
                Some(cause) => causes.push((cause, *strength)),
                None => self.report(
                    "missing_input",
                    claim.id(),
                    format!("cause '{id}' doesn't exist"),
                    "Define the cause, or remove it from driven_by.",
                ),
            }
        }
        let links = &self.links;
        let explained: f64 =
            causes.iter().flat_map(|(a, x)| causes.iter().map(move |(b, y)| x * y * links[*a][*b])).sum();
        if explained > 1.0 + 1e-9 {
            self.report(
                "impossible_causes",
                claim.id(),
                format!("its causes explain {:.0}% of its variation", explained * 100.0),
                "Lower the strengths in driven_by until they explain at most 100%.",
            );
        }
        (causes, libm::sqrt((1.0 - explained).max(0.0)))
    }

    /// Builds the input of a fact or assumption for every case.
    fn input(&mut self, node: usize, position: usize) {
        let graph = self.graph;
        let (metric, claim) = (self.nodes[node].metric, &graph.claims[self.nodes[node].claim]);
        let (metric, unit_scale) = (&graph.metrics[metric], self.units[metric].scale);
        let base = match claim_input(claim, metric.scale, unit_scale, position) {
            Ok(input) => input,
            Err((check, problem)) => {
                let object = self.name(node);
                self.report(check, object, problem, "Correct the numbers on this claim.");
                return;
            }
        };
        let mut inputs = vec![base; graph.cases.len().max(1)];
        for (case, input) in graph.cases.iter().zip(&mut inputs) {
            // Changing a fact is a mistake that unused_changes reports.
            let change = case.changes.iter().find(|c| c.metric == metric.id);
            let Some(change) = change.filter(|_| claim.kind == ClaimKind::Assumption) else { continue };
            // A metric's periods arrive in time order, so the n-th node takes the n-th changed value.
            let place = self.cells[self.nodes[node].metric].len() - 1;
            match changed_input(change, input, metric.scale, unit_scale, place) {
                Ok(changed) => *input = changed,
                Err((check, problem)) => {
                    let object = format!("case '{}', {}", case.id, metric.id);
                    self.report(check, object, problem, "Correct the numbers in this change.");
                }
            }
        }
        let ends = |input: &Input| match input {
            Input::Curve(curve) => [curve.at(-RANGE_EDGE), curve.at(RANGE_EDGE)],
            other => [middle(other); 2],
        };
        if let Some(problem) = outside_limits(metric, unit_scale, inputs.iter().flat_map(ends)) {
            let fix = "Correct the value, or the limits if they are wrong.";
            self.report("outside_limits", self.name(node), problem, fix);
        }
        self.nodes[node].differs_by = inputs.iter().any(|input| *input != inputs[0]).then_some(node);
        self.nodes[node].rule = Rule::Input(inputs);
    }

    /// A change that matches no input would silently do nothing.
    fn unused_changes(&mut self) {
        for case in &self.graph.cases {
            for change in &case.changes {
                let cells = self
                    .metric_numbers
                    .get(change.metric.as_str())
                    .map_or(&[][..], |metric| &self.cells[*metric]);
                let is_input =
                    |node: &usize| self.graph.claims[self.nodes[*node].claim].kind == ClaimKind::Assumption;
                let values = change.fixed_value.as_ref().map_or(0, |values| values.as_slice().len());
                if cells.is_empty() || !cells.iter().all(is_input) {
                    self.report(
                        "missing_input",
                        format!("case '{}'", case.id),
                        format!("it changes '{}', which is not an assumption", change.metric),
                        "Change an assumption instead. Facts and forecasts can't differ by case.",
                    );
                } else if values > cells.len() {
                    self.report(
                        "missing_field",
                        format!("case '{}', {}", case.id, change.metric),
                        format!("it has {values} values for {} periods", cells.len()),
                        "Give one value for each period of the assumption.",
                    );
                }
            }
        }
    }

    /// Every metric may sit in one block only. Metrics in no block are drawn in a block called "Other".
    fn view(&mut self) {
        let shown = self.graph.view.as_ref().and_then(|view| view.cases_show.as_ref());
        if let Some(metric) = shown.filter(|metric| !self.metric_numbers.contains_key(metric.as_str())) {
            let problem = format!("metric '{metric}' doesn't exist");
            self.report("unclear_view", "cases_show", problem, "Correct the name, or remove it.");
        }
        let mut placed = HashMap::new();
        for block in self.graph.view.iter().flat_map(|view| &view.blocks) {
            for metric in block.metrics.iter().chain(&block.headline) {
                if !self.metric_numbers.contains_key(metric.as_str()) {
                    let problem = format!("metric '{metric}' doesn't exist");
                    self.report("unclear_view", &block.id, problem, "Correct the name, or remove it.");
                } else if let Some(other) = placed.insert(metric, &block.id).filter(|id| **id != block.id) {
                    let problem = format!("metric '{metric}' is also in block '{other}'");
                    self.report("unclear_view", &block.id, problem, "Keep it in one of the two blocks.");
                }
            }
        }
    }

    /// Reads every formula and links it to its inputs. Returns the formula of each node that has one.
    fn formulas(&mut self) -> Vec<Option<Expression>> {
        let mut parsed: HashMap<usize, Option<Expression>> = HashMap::new();
        let mut reported = HashSet::new();
        let mut formulas = Vec::with_capacity(self.nodes.len());
        let mut size = 0;
        for node in 0..self.nodes.len() {
            let number = self.nodes[node].claim;
            let claim = &self.graph.claims[number];
            if claim.kind != ClaimKind::Forecast {
                formulas.push(None);
                continue;
            }
            let expression = parsed.entry(number).or_insert_with(|| self.read_formula(claim)).clone();
            size += expression.as_ref().map_or(0, |expression| self.size(expression, node));
            if size > MOST_STEPS {
                let problem = format!("the formulas of the graph take more than {MOST_STEPS} steps");
                self.report("too_large", self.name(node), problem, "Use shorter sums, or fewer periods.");
                return vec![None; self.nodes.len()];
            }
            if let Some(expression) = &expression {
                match self.references(expression, node) {
                    Ok(inputs) => self.nodes[node].inputs = inputs,
                    // A formula with a mistake would otherwise repeat it for every year.
                    Err(problem) if reported.insert((number, problem.clone())) => {
                        let object = self.name(node);
                        self.report(
                            "missing_input",
                            object,
                            problem,
                            "Add the missing claim, or correct the formula.",
                        );
                    }
                    Err(_) => {}
                }
            }
            formulas.push(expression);
        }
        formulas
    }

    /// How many steps the formula takes for one node. A sum takes one for each of its periods.
    fn size(&self, expression: &Expression, node: usize) -> u64 {
        let own = match expression {
            Expression::Sum { from, to, .. } => match (self.index(*from, node), self.index(*to, node)) {
                (Ok(from), Ok(to)) => u64::from(to.abs_diff(from)) + 1,
                _ => 1,
            },
            _ => 1,
        };
        own + expression.parts().into_iter().map(|part| self.size(part, node)).sum::<u64>()
    }

    fn read_formula(&mut self, claim: &Claim) -> Option<Expression> {
        let text = claim.formula.as_deref().unwrap_or("");
        let expression = match formula::parse(text) {
            Ok(expression) => expression,
            Err(problem) => {
                self.report("unreadable_formula", claim.id(), problem, "Correct the formula.");
                return None;
            }
        };
        if let Some(number) = self.number_as_condition(&expression, false) {
            let problem = format!("'if' needs a yes or no, and '{number}' is a number");
            let fix = format!("Compare it with something, such as {number} > 0.");
            self.report("unreadable_formula", claim.id(), problem, &fix);
            return None;
        }
        let metric = *self.metric_numbers.get(claim.metric.as_str())?;
        let wanted = &self.units[metric].dimensions;
        match self.dimensions(&expression) {
            Ok(Some(found)) if found != *wanted => {
                let problem = format!(
                    "the formula gives {}, but the metric needs {}",
                    units::describe(&found),
                    units::describe(wanted)
                );
                let fix = if found.is_empty() || wanted.is_empty() {
                    "Correct the formula or the unit. A plain number has the unit 'ratio'."
                } else {
                    "Correct the formula or the unit."
                };
                self.report("unit_mismatch", claim.id(), problem, fix);
            }
            Err(problem) => {
                self.report("unit_mismatch", claim.id(), problem, "Convert one side first.");
            }
            Ok(_) => {}
        }
        Some(expression)
    }

    /// The first number that decides an `if` without a comparison. "if(shops, 1, 0)" has no clear meaning.
    fn number_as_condition(&self, expression: &Expression, in_condition: bool) -> Option<String> {
        let parts = expression.parts();
        match expression {
            Expression::Call(Function::If, _) => [true, in_condition, in_condition]
                .into_iter()
                .zip(parts)
                .find_map(|(decides, part)| self.number_as_condition(part, decides)),
            Expression::Metric(id, _) | Expression::Sum { metric: id, .. } if in_condition => {
                let metric = &self.graph.metrics[*self.metric_numbers.get(id.as_str())?];
                let is_yes_or_no = metric.unit.starts_with("yes/no") || metric.unit.starts_with("chance");
                (!is_yes_or_no).then(|| id.clone())
            }
            Expression::Time if in_condition => Some("t".into()),
            Expression::GoalSeek { change, .. } if in_condition => Some(change.clone()),
            _ => {
                let compares = matches!(
                    expression,
                    Expression::Binary(
                        Operator::Less | Operator::LessOrEqual | Operator::Greater | Operator::GreaterOrEqual,
                        ..
                    )
                );
                parts.into_iter().find_map(|part| self.number_as_condition(part, in_condition && !compares))
            }
        }
    }

    /// The unit a formula produces. `None` means a bare zero, which fits any unit.
    fn dimensions(&self, expression: &Expression) -> Result<Option<Dimensions>, String> {
        let plain = || Some(Dimensions::new());
        // An unknown metric is reported as a missing input, so here it only has to fit anything.
        let of_metric =
            |id: &str| self.metric_numbers.get(id).map(|metric| self.units[*metric].dimensions.clone());
        let same = |a: Option<Dimensions>, b: Option<Dimensions>, verb: &str| match (a, b) {
            (Some(a), Some(b)) if a != b => {
                Err(format!("it {verb} {} and {}", units::describe(&a), units::describe(&b)))
            }
            (a, b) => Ok(a.or(b)),
        };
        let must_be_plain = |found: Option<Dimensions>, what: &str| match found {
            Some(found) if !found.is_empty() => {
                Err(format!("{what} needs a plain number, not {}", units::describe(&found)))
            }
            _ => Ok(()),
        };
        Ok(match expression {
            Expression::Number(0.0) => None,
            Expression::Number(_) | Expression::Time => plain(),
            Expression::Metric(id, _) | Expression::Sum { metric: id, .. } => of_metric(id),
            Expression::Negate(inner) | Expression::AcrossCases(inner) => self.dimensions(inner)?,
            Expression::Binary(operator, left, right) => {
                let (left, right) = (self.dimensions(left)?, self.dimensions(right)?);
                match operator {
                    Operator::Add | Operator::Subtract => same(left, right, "adds or subtracts")?,
                    Operator::Multiply => left.zip(right).map(|(a, b)| combine(a, &b, 1)),
                    Operator::Divide => left.zip(right).map(|(a, b)| combine(a, &b, -1)),
                    Operator::Power => {
                        must_be_plain(left, "a power")?;
                        must_be_plain(right, "a power")?;
                        plain()
                    }
                    _ => {
                        same(left, right, "compares")?;
                        plain()
                    }
                }
            }
            Expression::Call(function, arguments) => {
                let found: Result<Vec<_>, _> =
                    arguments.iter().map(|argument| self.dimensions(argument)).collect();
                let mut found = found?;
                match function {
                    Function::Min | Function::Max => {
                        let mut unit = None;
                        for next in found {
                            unit = same(unit, next, "compares")?;
                        }
                        unit
                    }
                    Function::If => {
                        let other = found.pop().flatten();
                        same(found.pop().flatten(), other, "chooses between")?
                    }
                    Function::Exp | Function::Ln | Function::Sqrt | Function::NormalCdf => {
                        must_be_plain(found.remove(0), "exp, ln, sqrt and normal_cdf")?;
                        plain()
                    }
                }
            }
            Expression::GoalSeek { change, target, equals, .. } => {
                same(of_metric(target), of_metric(equals), "compares")?;
                of_metric(change)
            }
        })
    }

    /// Node numbers that a formula reads when it is calculated for `node`.
    fn references(&self, expression: &Expression, node: usize) -> Result<Vec<usize>, String> {
        let mut found = BTreeSet::new();
        self.collect(expression, node, &mut found)?;
        Ok(found.into_iter().collect())
    }

    fn collect(
        &self,
        expression: &Expression,
        node: usize,
        found: &mut BTreeSet<usize>,
    ) -> Result<(), String> {
        for part in expression.parts() {
            self.collect(part, node, found)?;
        }
        match expression {
            Expression::Time => {
                self.time_index(node)?;
            }
            Expression::Metric(id, at) => {
                found.insert(self.find(id, *at, node)?);
            }
            Expression::Sum { metric, from, to } => {
                found.extend(self.span(metric, *from, *to, node)?);
            }
            Expression::GoalSeek { change, target, equals, .. } => {
                for id in [change, target, equals] {
                    found.insert(self.find(id, At::Only, node)?);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn time_index(&self, node: usize) -> Result<i32, String> {
        self.nodes[node].index.ok_or_else(|| "it uses 't', but its period is not on the timeline".into())
    }

    fn find(&self, id: &str, at: At, node: usize) -> Result<usize, String> {
        let metric = *self.metric_numbers.get(id).ok_or_else(|| format!("metric '{id}' doesn't exist"))?;
        let cells = &self.cells[metric];
        let index = match at {
            At::Only => {
                return match cells[..] {
                    [only] => Ok(only),
                    [] => Err(format!("'{id}' has no claim")),
                    _ => Err(format!("'{id}' has {} periods; choose one with [t] or a number", cells.len())),
                };
            }
            At::Relative(steps) => self.time_index(node)?.saturating_add(steps),
            At::Absolute(index) => index,
        };
        self.places
            .get(&(metric, index))
            .copied()
            .ok_or_else(|| format!("'{id}' has no claim for period {index}"))
    }

    /// The place on the timeline of one end of a sum.
    fn index(&self, at: At, node: usize) -> Result<i32, String> {
        match at {
            At::Relative(steps) => Ok(self.time_index(node)?.saturating_add(steps)),
            At::Absolute(index) => Ok(index),
            At::Only => Err("sum needs a span such as [1..10]".into()),
        }
    }

    fn span(&self, id: &str, from: At, to: At, node: usize) -> Result<Vec<usize>, String> {
        let (from, to) = (self.index(from, node)?, self.index(to, node)?);
        if from > to {
            return Err(format!("the span [{from}..{to}] of '{id}' runs backwards"));
        }
        (from..=to).map(|index| self.find(id, At::Absolute(index), node)).collect()
    }

    /// Sorts the nodes so that inputs come first, or reports the loop that makes it impossible.
    fn order(&self) -> Result<Vec<usize>, Problem> {
        let mut waiting: Vec<usize> = self.nodes.iter().map(|node| node.inputs.len()).collect();
        let mut used_by = vec![Vec::new(); self.nodes.len()];
        for (number, node) in self.nodes.iter().enumerate() {
            for input in &node.inputs {
                used_by[*input].push(number);
            }
        }
        let mut order: Vec<usize> = (0..self.nodes.len()).filter(|node| waiting[*node] == 0).collect();
        let mut next = 0;
        while let Some(&done) = order.get(next) {
            next += 1;
            for user in &used_by[done] {
                waiting[*user] -= 1;
                if waiting[*user] == 0 {
                    order.push(*user);
                }
            }
        }
        let Some(stuck) = waiting.iter().position(|count| *count > 0) else { return Ok(order) };
        // Every waiting node has a waiting input, so walking back must return to a node already seen.
        let mut path = vec![stuck];
        let start = loop {
            let last = path[path.len() - 1];
            let back = self.nodes[last].inputs.iter().find(|input| waiting[**input] > 0);
            let Some(&back) = back else { break 0 };
            if let Some(start) = path.iter().position(|node| *node == back) {
                break start;
            }
            path.push(back);
        };
        let mut names: Vec<_> = path[start..].iter().rev().map(|node| self.name(*node)).collect();
        names.push(names[0].clone());
        Err(Problem::new(
            "loop",
            &names[0],
            format!("it depends on itself: {}", names.join(" -> ")),
            "Break the loop, for example by using the previous period.",
        ))
    }

    /// Writes the calculation steps, once the order is known.
    fn steps(&mut self, formulas: Vec<Option<Expression>>, order: &[usize]) {
        for &node in order {
            let Some(expression) = &formulas[node] else { continue };
            let mut steps = Vec::new();
            if let Err(problem) = self.write(expression, node, order, &mut steps) {
                let object = self.name(node);
                self.report("unreadable_formula", object, problem, "Correct the formula.");
            }
            let (spans_cases, differs_by) = self.use_of_cases(expression, node);
            if let Some(cause) = differs_by.filter(|_| spans_cases) {
                let (object, cause) = (self.name(node), self.name(cause));
                self.report(
                    "mixes_cases",
                    object,
                    format!("it combines an average over cases with {cause}, which differs by case"),
                    "Put the whole formula inside across_cases().",
                );
            }
            let node = &mut self.nodes[node];
            (node.spans_cases, node.differs_by) = (spans_cases, differs_by);
            node.rule = Rule::Formula(steps);
        }
    }

    /// Whether the expression averages over cases, and which assumption makes it differ by case.
    fn use_of_cases(&self, expression: &Expression, node: usize) -> (bool, Option<usize>) {
        let inputs = match expression {
            Expression::AcrossCases(_) => return (true, None),
            // The answer replaces `change`, so what `change` itself holds doesn't matter.
            Expression::GoalSeek { target, equals, .. } => {
                [target, equals].into_iter().flat_map(|id| self.find(id, At::Only, node)).collect()
            }
            Expression::Metric(..) | Expression::Sum { .. } => {
                self.references(expression, node).unwrap_or_default()
            }
            _ => Vec::new(),
        };
        let of_inputs = inputs.iter().map(|n| (self.nodes[*n].spans_cases, self.nodes[*n].differs_by));
        let of_parts = expression.parts().into_iter().map(|part| self.use_of_cases(part, node));
        of_inputs.chain(of_parts).fold((false, None), |all, next| (all.0 || next.0, all.1.or(next.1)))
    }

    fn write(
        &self,
        expression: &Expression,
        node: usize,
        order: &[usize],
        steps: &mut Vec<Step>,
    ) -> Result<(), String> {
        for part in expression.parts() {
            self.write(part, node, order, steps)?;
        }
        match expression {
            Expression::Number(number) => steps.push(Step::Number(*number)),
            Expression::Time => steps.push(Step::Number(f64::from(self.time_index(node)?))),
            Expression::Metric(id, at) => steps.push(Step::Load(self.find(id, *at, node)?)),
            Expression::Negate(_) => steps.push(Step::Negate),
            Expression::AcrossCases(_) => steps.push(Step::AcrossCases),
            Expression::Binary(operator, ..) => steps.push(Step::Binary(*operator)),
            Expression::Call(function, arguments) => steps.push(Step::Call(*function, arguments.len())),
            Expression::Sum { metric, from, to } => {
                for (count, input) in self.span(metric, *from, *to, node)?.into_iter().enumerate() {
                    steps.push(Step::Load(input));
                    if count > 0 {
                        steps.push(Step::Binary(Operator::Add));
                    }
                }
            }
            Expression::GoalSeek { change, target, equals, low, high } => {
                let find = |id: &str| self.find(id, At::Only, node);
                let (changed, target, equals) = (find(change)?, find(target)?, find(equals)?);
                if self.graph.claims[self.nodes[changed].claim].kind == ClaimKind::Forecast {
                    return Err(format!("goal_seek can only change an input, and '{change}' is calculated"));
                }
                let path = self.path(changed, &[target, equals], order);
                let inner = path.iter().filter_map(|node| match &self.nodes[*node].rule {
                    Rule::Formula(steps) => Some(steps),
                    Rule::Input(_) => None,
                });
                let depths = inner.flatten().filter_map(|step| match step {
                    Step::GoalSeek(seek) => Some(seek.depth),
                    _ => None,
                });
                let depth = 1 + depths.max().unwrap_or(0);
                // Every level takes about 30 times as long.
                if depth > 2 {
                    return Err("a goal_seek can depend on one other goal_seek, but not on two".into());
                }
                steps.push(Step::GoalSeek(Box::new(GoalSeek {
                    change: changed,
                    target,
                    equals,
                    low: *low,
                    high: *high,
                    path,
                    depth,
                })));
            }
        }
        Ok(())
    }

    /// Formulas that both depend on `change` and lead to one of `targets`, in calculation order.
    fn path(&self, change: usize, targets: &[usize], order: &[usize]) -> Vec<usize> {
        let mut affected = vec![false; self.nodes.len()];
        affected[change] = true;
        for &node in order {
            affected[node] |= self.nodes[node].inputs.iter().any(|input| affected[*input]);
        }
        let needed = leading_to(&self.nodes, order, targets);
        order.iter().copied().filter(|n| *n != change && affected[*n] && needed[*n]).collect()
    }

    fn decision(&mut self) -> Option<usize> {
        let metric = &self.graph.decision.as_ref()?.metric;
        self.find(metric, At::Only, 0)
            .map_err(|problem| {
                self.report("missing_input", "decision", problem, "Name a metric with one value.");
            })
            .ok()
    }
}

type InputProblem = (&'static str, String);

fn claim_input(claim: &Claim, scale: Scale, unit_scale: f64, position: usize) -> Result<Input, InputProblem> {
    if let (Some(low), Some(high), Some(middle)) =
        (claim.low, claim.high, claim.middle.or(single(claim.value.as_ref())))
    {
        return range([low, middle, high], scale, unit_scale);
    }
    if let Some(curve) = &claim.curve {
        return Curve::from_named(curve, unit_scale)
            .map(Input::Curve)
            .map_err(|problem| ("range_out_of_order", problem));
    }
    if let Some(probability) = claim.probability {
        return if (0.0..=1.0).contains(&probability) {
            Ok(Input::Chance(probability))
        } else {
            Err(("outside_limits", "a probability must be from 0 to 1".into()))
        };
    }
    fixed(claim.value.as_ref().or(claim.fixed_value.as_ref()), unit_scale, position)
}

fn changed_input(
    change: &Change,
    base: &Input,
    scale: Scale,
    unit_scale: f64,
    position: usize,
) -> Result<Input, InputProblem> {
    match (change.low, change.middle, change.high) {
        (Some(low), Some(middle), Some(high)) => range([low, middle, high], scale, unit_scale),
        (None, Some(middle), None) => match base {
            Input::Curve(curve) => curve
                .moved_to(middle * unit_scale)
                .map(Input::Curve)
                .map_err(|problem| ("range_out_of_order", problem)),
            _ => Err(("missing_field", "only a range can be moved by its middle".into())),
        },
        _ => fixed(change.fixed_value.as_ref(), unit_scale, position),
    }
}

fn range(numbers: [f64; 3], scale: Scale, unit_scale: f64) -> Result<Input, InputProblem> {
    let [low, middle, high] = numbers.map(|number| number * unit_scale);
    Curve::from_range(scale, low, middle, high)
        .map(Input::Curve)
        .map_err(|problem| ("range_out_of_order", problem))
}

fn fixed(values: Option<&OneOrMany<f64>>, unit_scale: f64, position: usize) -> Result<Input, InputProblem> {
    match values.map(OneOrMany::as_slice).and_then(|values| values.get(position)) {
        Some(value) => Ok(Input::Fixed(value * unit_scale)),
        None => Err(("missing_field", "it has no value for this period".into())),
    }
}

fn single(values: Option<&OneOrMany<f64>>) -> Option<f64> {
    match values?.as_slice() {
        [only] => Some(*only),
        _ => None,
    }
}

/// Describes the first value that the metric can't have.
pub fn outside_limits(
    metric: &Metric,
    unit_scale: f64,
    mut values: impl Iterator<Item = f64>,
) -> Option<String> {
    let (lowest, highest) = limits(metric, unit_scale);
    // Rounding may push a value just past a limit that it is meant to reach.
    let slack = 1e-9 * unit_scale;
    let value = values.find(|value| *value < lowest - slack || *value > highest + slack)?;
    Some(format!("{} {} is outside the metric's limits", rounded(value / unit_scale), metric.unit))
}

/// Six significant digits, so that a message says 125 and not 124.99999999999999.
fn rounded(value: f64) -> f64 {
    format!("{value:.5e}").parse().unwrap_or(value)
}

/// The value used when nothing is left to chance.
pub fn middle(input: &Input) -> f64 {
    match input {
        Input::Fixed(value) | Input::Chance(value) => *value,
        Input::Curve(curve) => curve.at(0.0),
    }
}

/// The metric's limits as plain numbers. Its scale can set limits too: a share is always from 0% to 100%.
pub fn limits(metric: &Metric, unit_scale: f64) -> (f64, f64) {
    let (lowest, highest) = match metric.scale {
        Scale::Plain => (f64::NEG_INFINITY, f64::INFINITY),
        Scale::Positive => (0.0, f64::INFINITY),
        Scale::Share => (0.0, 1.0),
    };
    (
        metric.lowest.map_or(lowest, |limit| lowest.max(limit * unit_scale)),
        metric.highest.map_or(highest, |limit| highest.min(limit * unit_scale)),
    )
}

fn combine(mut left: Dimensions, right: &Dimensions, sign: i32) -> Dimensions {
    for (name, power) in right {
        *left.entry(name.clone()).or_insert(0) += sign * power;
    }
    left.retain(|_, power| *power != 0);
    left
}

/// The words of a name in any order, so "UK bus tickets" and "ticket_bus_uk" are the same.
fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| units::singular(&word.to_lowercase()))
        .filter(|word| !["of", "the", "in", "a", "for"].contains(&word.as_str()))
        .collect()
}
