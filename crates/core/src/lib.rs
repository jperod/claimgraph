//! Checks, calculates and draws claim graphs.
//!
//! `program` checks a graph and turns it into calculation steps, `evaluate` runs them, `analysis` adds random draws
//! and the break test, and `draw` turns the results into a picture.
//!
//! Python and the browser both call [`run`] with the same JSON, so a number recalculated in the page can't differ
//! from the published one.

pub mod analysis;
pub mod curves;
pub mod draw;
pub mod evaluate;
pub mod format;
pub mod formula;
pub mod layout;
pub mod model;
pub mod program;
pub mod solver;
pub mod units;

use serde::{Deserialize, Serialize};

use analysis::{Options, Results};
use draw::DrawOptions;
use model::{Graph, Problem};

/// More would only cost time: long before this, the random error is far smaller than that of any assumption. A large
/// graph has a lower limit, because of its memory.
const MOST_DRAWS: usize = 1_000_000;

/// The page is JavaScript, which rounds larger whole numbers. It would then use other draws than Python.
const LARGEST_SEED: u64 = (1 << 53) - 1;

#[derive(Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
enum Request {
    /// Lists every reason the graph is rejected.
    Check {
        graph: Graph,
    },
    Calculate {
        graph: Graph,
        options: Options,
    },
    Draw {
        graph: Graph,
        results: Results,
        #[serde(default)]
        options: DrawOptions,
    },
    /// Writes values with their units for people to read: one value, or the two ends of a range. A value that is
    /// missing has no answer.
    Format {
        values: Vec<(Vec<Option<f64>>, String)>,
    },
    /// The page's colours as CSS.
    PageColours,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Response {
    Problems(Vec<Problem>),
    Results(Box<Results>),
    Svg(String),
    Texts(Vec<String>),
    Css(String),
    /// The request itself could not be read. This is a mistake in the caller, not in the graph.
    Unreadable(String),
}

/// Answers one JSON request with one JSON response.
pub fn run(request: &str) -> String {
    let response = match serde_json::from_str(request) {
        Err(error) => Response::Unreadable(error.to_string()),
        Ok(Request::Check { graph }) => {
            Response::Problems(program::compile(&graph).err().unwrap_or_default())
        }
        Ok(Request::Calculate { options, .. }) if !(1..=MOST_DRAWS).contains(&options.draws) => {
            Response::Unreadable(format!("draws must be from 1 to {MOST_DRAWS}"))
        }
        Ok(Request::Calculate { options, .. }) if options.seed > LARGEST_SEED => {
            Response::Unreadable(format!("the seed must be from 0 to {LARGEST_SEED}"))
        }
        Ok(Request::Calculate { graph, options }) => match analysis::calculate(&graph, options) {
            Ok(results) => Response::Results(Box::new(results)),
            Err(problems) => Response::Problems(problems),
        },
        Ok(Request::Draw { graph, results, options }) => {
            Response::Svg(draw::draw(&graph, &results, &options))
        }
        Ok(Request::Format { values }) => {
            let text = |(numbers, unit): &(Vec<Option<f64>>, String)| {
                if let [Some(low), Some(high)] = numbers[..] {
                    return format::pair(low, high, unit, " to ");
                }
                let one =
                    |number: &Option<f64>| number.map_or("no answer".into(), |n| format::value(n, unit));
                numbers.iter().map(one).collect::<Vec<String>>().join(" to ")
            };
            Response::Texts(values.iter().map(text).collect())
        }
        Ok(Request::PageColours) => Response::Css(draw::page_colours()),
    };
    serde_json::to_string(&response).unwrap_or_else(|error| format!("{{\"unreadable\":\"{error}\"}}"))
}
