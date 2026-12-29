//! Runs a program for many lanes at once. A lane is one case, or one random draw.

use crate::curves::normal_share_below;
use crate::formula::{Function, Operator};
use crate::program::{GoalSeek, Program, Rule, Step};
use crate::solver::find_zero;

/// One column of values per node, one value per lane.
pub struct Table {
    pub lanes: usize,
    values: Vec<f64>,
}

impl Table {
    pub fn new(nodes: usize, lanes: usize) -> Self {
        Self { lanes, values: vec![0.0; nodes * lanes] }
    }

    pub fn column(&self, node: usize) -> &[f64] {
        &self.values[node * self.lanes..][..self.lanes]
    }

    pub fn column_mut(&mut self, node: usize) -> &mut [f64] {
        &mut self.values[node * self.lanes..][..self.lanes]
    }
}

/// Working memory that is reused between nodes.
struct Stack {
    lanes: usize,
    columns: Vec<Vec<f64>>,
    depth: usize,
}

impl Stack {
    fn push(&mut self) -> &mut [f64] {
        if self.depth == self.columns.len() {
            self.columns.push(vec![0.0; self.lanes]);
        }
        self.depth += 1;
        &mut self.columns[self.depth - 1]
    }

    fn top(&mut self) -> &mut [f64] {
        &mut self.columns[self.depth - 1]
    }

    /// Takes the top column off and merges it into the one below.
    ///
    /// An undefined value must reach the result, where it is reported. Without the check, `min`, a comparison or
    /// another division could turn it into an ordinary number again.
    fn merge(&mut self, combine: impl Fn(f64, f64) -> f64) {
        self.depth -= 1;
        let (below, top) = self.columns.split_at_mut(self.depth);
        for (a, b) in below[self.depth - 1].iter_mut().zip(&top[0]) {
            *a = if a.is_finite() && b.is_finite() { combine(*a, *b) } else { f64::NAN };
        }
    }

    fn change(&mut self, function: impl Fn(f64) -> f64) {
        for value in self.top() {
            *value = if value.is_finite() { function(*value) } else { f64::NAN };
        }
    }
}

/// A goal seek without an answer between its bounds.
pub struct Unsolved {
    pub node: usize,
    pub lane: usize,
}

pub struct Evaluator<'a> {
    program: &'a Program,
    /// Weight of each lane, when lanes are cases. Empty for random draws.
    weights: &'a [f64],
    /// Lanes that belong together: one for every case.
    cases: usize,
    stack: Stack,
    /// Goal seeks that found no answer and stopped at a bound.
    pub unsolved: Vec<Unsolved>,
}

impl<'a> Evaluator<'a> {
    pub fn new(program: &'a Program, weights: &'a [f64], cases: usize, lanes: usize) -> Self {
        let stack = Stack { lanes, columns: Vec::new(), depth: 0 };
        Self { program, weights, cases, stack, unsolved: Vec::new() }
    }

    /// Calculates the formulas in `order`. Their inputs must already be in the table.
    pub fn run(&mut self, order: &[usize], table: &mut Table) {
        for &node in order {
            self.node(node, table);
        }
    }

    fn node(&mut self, node: usize, table: &mut Table) {
        let program = self.program;
        let Rule::Formula(steps) = &program.nodes[node].rule else { return };
        for step in steps {
            match step {
                Step::Number(number) => self.stack.push().fill(*number),
                Step::Load(input) => self.stack.push().copy_from_slice(table.column(*input)),
                Step::Negate => self.stack.change(|value| -value),
                Step::Binary(operator) => self.binary(*operator),
                Step::Call(function, count) => self.call(*function, *count),
                Step::AcrossCases => {
                    let (weights, cases) = (self.weights.chunks(self.cases), self.cases);
                    for (values, weights) in self.stack.top().chunks_mut(cases).zip(weights) {
                        let average = values.iter().zip(weights).map(|(value, weight)| value * weight).sum();
                        values.fill(average);
                    }
                }
                Step::GoalSeek(seek) => {
                    let (answer, lanes) = self.goal_seek(seek, table);
                    self.unsolved.extend(lanes.into_iter().map(|lane| Unsolved { node, lane }));
                    self.stack.push().copy_from_slice(&answer);
                }
            }
        }
        table.column_mut(node).copy_from_slice(self.stack.top());
        self.stack.depth -= 1;
    }

    fn binary(&mut self, operator: Operator) {
        let yes = |condition: bool| if condition { 1.0 } else { 0.0 };
        match operator {
            Operator::Add => self.stack.merge(|a, b| a + b),
            Operator::Subtract => self.stack.merge(|a, b| a - b),
            Operator::Multiply => self.stack.merge(|a, b| a * b),
            Operator::Divide => self.stack.merge(|a, b| a / b),
            Operator::Power => self.stack.merge(libm::pow),
            Operator::Less => self.stack.merge(|a, b| yes(a < b)),
            Operator::LessOrEqual => self.stack.merge(|a, b| yes(a <= b)),
            Operator::Greater => self.stack.merge(|a, b| yes(a > b)),
            Operator::GreaterOrEqual => self.stack.merge(|a, b| yes(a >= b)),
        }
    }

    fn call(&mut self, function: Function, count: usize) {
        match function {
            Function::Min => (1..count).for_each(|_| self.stack.merge(f64::min)),
            Function::Max => (1..count).for_each(|_| self.stack.merge(f64::max)),
            Function::Exp => self.stack.change(libm::exp),
            Function::Ln => self.stack.change(libm::log),
            Function::Sqrt => self.stack.change(libm::sqrt),
            Function::NormalCdf => self.stack.change(normal_share_below),
            // Only the side that is chosen has to be defined. With every assumption at its middle, a yes/no number is the
            // chance of a yes, so the likelier side counts.
            Function::If => self.arguments(3, |v| match v[0] {
                condition if !condition.is_finite() => f64::NAN,
                condition if condition > 0.5 => v[1],
                _ => v[2],
            }),
        }
    }

    /// Replaces the top `count` columns by one result per lane.
    fn arguments(&mut self, count: usize, result: impl Fn(&[f64]) -> f64) {
        let first = self.stack.depth - count;
        let mut values = [0.0; 3];
        for lane in 0..self.stack.lanes {
            for (value, column) in values.iter_mut().zip(&self.stack.columns[first..][..count]) {
                *value = column[lane];
            }
            self.stack.columns[first][lane] = result(&values[..count]);
        }
        self.stack.depth = first + 1;
    }

    /// Finds, in every lane, the value of one input at which `target` equals `equals`.
    ///
    /// A lane without an answer between the bounds is listed, and gets the bound on the side where its answer would
    /// be. The other lanes show which side that is: if the target falls as the input rises, a target that is always
    /// too low needs an input below the lower bound.
    fn goal_seek(&mut self, seek: &GoalSeek, table: &mut Table) -> (Vec<f64>, Vec<usize>) {
        let already_listed = self.unsolved.len();
        let touched = || seek.path.iter().chain([&seek.change]);
        let saved: Vec<Vec<f64>> = touched().map(|node| table.column(*node).to_vec()).collect();
        let mut gap = |evaluator: &mut Self, tried: &[f64]| -> Vec<f64> {
            table.column_mut(seek.change).copy_from_slice(tried);
            for &node in &seek.path {
                evaluator.node(node, table);
            }
            let (target, equals) = (table.column(seek.target), table.column(seek.equals));
            target.iter().zip(equals).map(|(a, b)| a - b).collect()
        };

        let lanes = self.stack.lanes;
        let mut low = vec![seek.low; lanes];
        let mut high = vec![seek.high; lanes];
        let gap_low = gap(self, &low);
        let gap_high = gap(self, &high);
        // Two zeros mean that the input has no effect, so any value would do.
        let has_answer = |lane: &usize| {
            let (at_low, at_high) = (gap_low[*lane], gap_high[*lane]);
            at_low * at_high <= 0.0 && at_low.is_finite() && at_high.is_finite() && at_low != at_high
        };
        let (solved, mut unsolved): (Vec<usize>, Vec<usize>) = (0..lanes).partition(has_answer);
        let falling = solved.iter().filter(|lane| gap_low[**lane] > gap_high[**lane]).count();
        let rising = solved.len() - falling;
        let bound = |lane: usize| {
            let is_above = if falling == rising {
                gap_high[lane].abs() < gap_low[lane].abs()
            } else {
                (falling > rising) == (gap_low[lane] > 0.0)
            };
            if is_above { seek.high } else { seek.low }
        };
        for &lane in &unsolved {
            (low[lane], high[lane]) = (bound(lane), bound(lane));
        }
        let largest: Vec<f64> = gap_low.iter().zip(&gap_high).map(|(a, b)| a.abs().max(b.abs())).collect();
        let (mut answer, gaps) =
            find_zero(low, high, gap_low.clone(), gap_high.clone(), |tried| gap(self, tried));
        for lane in solved {
            // A gap that is still wide means that the target jumps past `equals` without ever reaching it.
            if !gaps[lane].iter().all(|gap| gap.abs() <= 1e-6 * largest[lane]) {
                answer[lane] = bound(lane);
                unsolved.push(lane);
            }
        }
        unsolved.sort_unstable();
        for (node, column) in touched().zip(&saved) {
            table.column_mut(*node).copy_from_slice(column);
        }
        // Searches inside this one don't count while it only tries values.
        self.unsolved.truncate(already_listed);
        (answer, unsolved)
    }
}
