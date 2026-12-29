//! The graph as it is stored in JSON. The Pydantic models in `models.py` write exactly this shape.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A stretch of time, or a single day when `start` is absent.
///
/// Dates are ISO text, so they sort correctly. `end` comes first because periods are sorted by it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Period {
    pub end: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
}

impl Period {
    pub fn label(&self) -> String {
        match &self.start {
            Some(start) => format!("{start} to {}", self.end),
            None => self.end.clone(),
        }
    }
}

/// Consecutive periods that formulas step through with `[t]` and `[t-1]`.
#[derive(Clone, Debug, Deserialize)]
pub struct Timeline {
    pub first_index: i32,
    pub periods: Vec<Period>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    #[default]
    Plain,
    Positive,
    Share,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Metric {
    pub id: String,
    pub name: String,
    pub unit: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub scale: Scale,
    pub lowest: Option<f64>,
    pub highest: Option<f64>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub distinct_from: BTreeMap<String, String>,
    #[serde(default)]
    pub topic: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimKind {
    Fact,
    Actual,
    Assumption,
    Forecast,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum OneOrMany<T> {
    One(T),
    Many(Vec<T>),
}

impl<T> OneOrMany<T> {
    pub fn as_slice(&self) -> &[T] {
        match self {
            Self::One(item) => std::slice::from_ref(item),
            Self::Many(items) => items,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Source {
    pub published_on: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NamedCurve {
    Normal { mean: f64, standard_deviation: f64 },
    LogNormal { median: f64, log_standard_deviation: f64 },
    Beta { alpha: f64, beta: f64 },
}

#[derive(Clone, Debug, Deserialize)]
pub struct Claim {
    pub id: Option<String>,
    pub kind: ClaimKind,
    pub metric: String,
    pub period: OneOrMany<Period>,
    pub unit: String,
    #[serde(default)]
    pub sources: Vec<Source>,
    pub value: Option<OneOrMany<f64>>,
    pub low: Option<f64>,
    pub middle: Option<f64>,
    pub high: Option<f64>,
    pub probability: Option<f64>,
    pub curve: Option<NamedCurve>,
    pub fixed_value: Option<OneOrMany<f64>>,
    #[serde(default)]
    pub driven_by: BTreeMap<String, f64>,
    pub formula: Option<String>,
}

impl Claim {
    pub fn id(&self) -> &str {
        self.id.as_deref().unwrap_or(&self.metric)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Cause {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CauseLink {
    pub between: (String, String),
    pub correlation: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Event {
    pub id: String,
    pub name: String,
    pub probability: f64,
    #[serde(default)]
    pub sources: Vec<Source>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Weight {
    Fixed(f64),
    ByAnswer { event: String, if_yes: f64, if_no: f64 },
}

/// What a case changes about one assumption: a new range, only a new middle, or new fixed values.
#[derive(Clone, Debug, Deserialize)]
pub struct Change {
    pub metric: String,
    pub low: Option<f64>,
    pub middle: Option<f64>,
    pub high: Option<f64>,
    pub fixed_value: Option<OneOrMany<f64>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Case {
    pub id: String,
    pub name: String,
    pub weight: Weight,
    #[serde(default)]
    pub changes: Vec<Change>,
    #[serde(default)]
    pub sources: Vec<Source>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Settlement {
    pub metric: String,
    pub period: Period,
    /// Ids of two claims.
    pub chosen: String,
    pub rejected: String,
}

/// The number the whole graph exists to decide on, and the line it has to stay above.
#[derive(Clone, Debug, Deserialize)]
pub struct Decision {
    pub metric: String,
    pub above: f64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Block {
    pub id: String,
    pub label: String,
    pub metrics: Vec<String>,
    /// The metric whose value is printed on the closed block. Defaults to the last one.
    pub headline: Option<String>,
    #[serde(default)]
    pub open: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct View {
    pub blocks: Vec<Block>,
    /// The metric whose value is listed for every case.
    pub cases_show: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Graph {
    pub title: String,
    pub as_of: String,
    pub timeline: Option<Timeline>,
    pub metrics: Vec<Metric>,
    pub claims: Vec<Claim>,
    #[serde(default)]
    pub causes: Vec<Cause>,
    #[serde(default)]
    pub cause_links: Vec<CauseLink>,
    #[serde(default)]
    pub events: Vec<Event>,
    #[serde(default)]
    pub cases: Vec<Case>,
    pub main_case: Option<String>,
    #[serde(default)]
    pub settlements: Vec<Settlement>,
    pub decision: Option<Decision>,
    pub view: Option<View>,
}

/// One reason the graph is rejected, written so that an agent can fix it without reading the code.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Problem {
    pub check: &'static str,
    pub object: String,
    pub problem: String,
    pub fix: String,
}

impl Problem {
    pub fn new(
        check: &'static str,
        object: impl Into<String>,
        problem: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self { check, object: object.into(), problem: problem.into(), fix: fix.into() }
    }
}
