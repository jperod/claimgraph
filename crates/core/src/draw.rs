//! Draws the graph as SVG. The page and the PNG use the same drawing, so they can't drift apart.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use serde::Deserialize;

use crate::analysis::{MetricResult, Results};
use crate::format;
use crate::layout::{self, Line, Size};
use crate::model::{Block, ClaimKind, Graph, Metric};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct DrawOptions {
    /// Blocks to open. When absent, the view decides.
    pub open: Option<Vec<String>>,
    pub style: Style,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// A picture that stands alone, with title and legend.
    #[default]
    Picture,
    /// A part of the page, which has its own title and sets the colours for light and dark.
    Page,
}

/// Name, light colour, dark colour.
const COLOURS: [(&str, &str, &str); 11] = [
    ("surface", "#ffffff", "#191919"),
    ("card", "#ffffff", "#222222"),
    ("border", "#d9d9d9", "#3d3d3d"),
    ("ink", "#191919", "#efefef"),
    ("muted", "#666666", "#9c9c9c"),
    ("line", "#c4c4c4", "#555555"),
    ("fact", "#257de0", "#338ced"),
    ("assumption", "#f47230", "#e76624"),
    ("forecast", "#00b894", "#00a888"),
    ("warning", "#fbb315", "#fbb315"),
    ("on-warning", "#191919", "#191919"),
];

/// The colours as CSS variables, for the page.
pub fn page_colours() -> String {
    let list = |pick: fn(&(&'static str, &'static str, &'static str)) -> &'static str| {
        COLOURS.iter().map(|colour| format!("--{}:{};", colour.0, pick(colour))).collect::<String>()
    };
    let (light, dark) = (list(|c| c.1), list(|c| c.2));
    format!(":root{{{light}}}\n@media (prefers-color-scheme:dark){{:root{{{dark}}}}}")
}

fn style_sheet(style: Style) -> String {
    let colour = |name: &str| match style {
        Style::Page => format!("var(--{name})"),
        Style::Picture => {
            let found = COLOURS.iter().find(|colour| colour.0 == name);
            found.map_or("#000000", |colour| colour.1).to_string()
        }
    };
    let mut css = String::from("text{font-family:Inter,system-ui,sans-serif;font-size:12px}");
    for (selector, name) in [("text", "ink"), (".muted", "muted"), (".surface", "surface")] {
        let _ = write!(css, "{selector}{{fill:{}}}", colour(name));
    }
    for kind in ["fact", "assumption", "forecast", "warning", "on-warning"] {
        let _ = write!(css, ".{kind}{{fill:{}}}", colour(kind));
    }
    let _ = write!(css, ".link{{fill:none;stroke:{};stroke-linecap:round}}", colour("line"));
    css += ".certain{opacity:.45}";
    let _ = write!(css, ".box{{fill:{};stroke:{}}}", colour("card"), colour("border"));
    css + ".small{font-size:11px}.strong{font-weight:600}.end{text-anchor:end}.title{font-size:13px;font-weight:600}\
           .value{font-size:20px;font-weight:600}.long{font-size:15px}.heading{font-size:22px;font-weight:600}"
}

const CLOSED_WIDTH: f64 = 232.0;
const OPEN_WIDTH: f64 = 340.0;
const PADDING: f64 = 14.0;
const ROW_HEIGHT: f64 = 22.0;
const TITLE_HEIGHT: f64 = 38.0;
const MARGIN: f64 = 32.0;
/// Blocks that the diagram adds itself. An id can't hold a space, so these never clash with a block of the graph.
const CASES: &str = "all cases";
const OTHER: &str = "other metrics";

struct Card {
    id: String,
    label: String,
    /// All metrics in the block, so that the page can find the block of a metric that isn't shown.
    metrics: Vec<String>,
    body: Body,
    can_change_answer: usize,
}

enum Body {
    /// Without a name when the block already carries it.
    Closed {
        name: Option<String>,
        value: String,
        range: Option<String>,
        counts: [usize; 3],
    },
    Open(Vec<Row>),
}

struct Row {
    /// The attribute the page uses to know what was clicked, such as `data-metric="sales"`.
    target: (&'static str, String),
    kind: Option<ClaimKind>,
    name: String,
    value: String,
    can_change_answer: bool,
}

impl Card {
    fn size(&self) -> Size {
        match &self.body {
            Body::Closed { name, range, .. } => {
                let lines = f64::from(u8::from(name.is_some()) + u8::from(range.is_some()));
                Size { width: CLOSED_WIDTH, height: 86.0 + 16.0 * lines }
            }
            Body::Open(rows) => {
                Size { width: OPEN_WIDTH, height: TITLE_HEIGHT + ROW_HEIGHT * rows.len() as f64 + 8.0 }
            }
        }
    }
}

pub fn draw(graph: &Graph, results: &Results, options: &DrawOptions) -> String {
    let blocks = blocks(graph);
    let drawing = Drawing { graph, results };
    let is_open = |block: &Block| match &options.open {
        Some(open) => open.contains(&block.id),
        None => block.open,
    };
    let mut cards: Vec<Card> = blocks.iter().map(|block| drawing.card(block, is_open(block))).collect();
    if !graph.cases.is_empty() {
        cards.push(drawing.cases_card());
    }
    let links = drawing.links(&blocks);
    let sizes: Vec<Size> = cards.iter().map(Card::size).collect();
    let lines: Vec<Line> = links.keys().map(|(from, to)| Line { from: *from, to: *to }).collect();
    let only_facts = |block: &Block| {
        block.metrics.iter().all(|id| {
            results.metrics.get(id).is_none_or(|m| matches!(m.kind, ClaimKind::Fact | ClaimKind::Actual))
        })
    };
    let mut keep_low: Vec<bool> = blocks.iter().map(only_facts).collect();
    keep_low.resize(cards.len(), false);
    let decides = |block: &Block| graph.decision.as_ref().is_some_and(|d| block.metrics.contains(&d.metric));
    let layout = layout::layout(&sizes, &lines, blocks.iter().position(decides), &keep_low);

    let header = if options.style == Style::Picture { drawing.header() } else { String::new() };
    let top = MARGIN + if header.is_empty() { 0.0 } else { 104.0 };
    // The header needs some width even when the graph is tiny.
    let width = layout.width.max(if header.is_empty() { 0.0 } else { 780.0 }) + 2.0 * MARGIN;
    let height = layout.height + top + MARGIN;
    let left = (width - layout.width) / 2.0;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.0}\" height=\"{height:.0}\" \
         viewBox=\"0 0 {width:.0} {height:.0}\" class=\"claimgraph\"><style>{}</style>{WARNING_MARK}\
         <rect class=\"surface\" width=\"100%\" height=\"100%\"/>{header}\
         <g transform=\"translate({left:.1} {top:.1})\">",
        style_sheet(options.style)
    );
    let largest = links.values().copied().fold(0.0, f64::max);
    for (((from, to), swing), path) in links.iter().zip(&layout.paths) {
        // Lines that carry no uncertainty stay visible, but in the background.
        let class = if *swing > 0.0 { "link" } else { "link certain" };
        let thickness = 1.25 + if largest > 0.0 { 6.0 * swing / largest } else { 0.0 };
        let _ = write!(
            svg,
            "<path class=\"{class}\" data-from=\"{}\" data-to=\"{}\" stroke-width=\"{thickness:.2}\" d=\"{path}\"/>",
            escape(&cards[*from].id),
            escape(&cards[*to].id)
        );
    }
    for (card, place) in cards.iter().zip(&layout.places) {
        let _ = write!(svg, "<g transform=\"translate({:.1} {:.1})\">", place.x, place.y);
        draw_card(&mut svg, card);
        svg += "</g>";
    }
    svg + "</g></svg>"
}

/// The agent's blocks, with metrics it left out in "Other". Without a view there is one block per topic, and a
/// metric without a topic gets its own block.
fn blocks(graph: &Graph) -> Vec<Block> {
    let used: BTreeSet<&str> = graph.claims.iter().map(|claim| claim.metric.as_str()).collect();
    let metrics = graph.metrics.iter().filter(|metric| used.contains(metric.id.as_str()));
    let mut blocks: Vec<Block> = Vec::new();
    if let Some(view) = &graph.view {
        blocks.clone_from(&view.blocks);
        let placed: BTreeSet<&String> = view.blocks.iter().flat_map(|block| &block.metrics).collect();
        let left: Vec<String> = metrics.map(|m| m.id.clone()).filter(|id| !placed.contains(id)).collect();
        if !left.is_empty() {
            blocks.push(Block { id: OTHER.into(), label: "Other".into(), metrics: left, ..Block::default() });
        }
        return blocks;
    }
    for metric in metrics {
        // A topic can have the same name as a metric.
        let topic =
            if metric.topic.is_empty() { metric.id.clone() } else { format!("topic {}", metric.topic) };
        match blocks.iter_mut().find(|block| block.id == topic) {
            Some(block) => block.metrics.push(metric.id.clone()),
            None => {
                let label = if metric.topic.is_empty() { &metric.name } else { &metric.topic };
                blocks.push(Block {
                    id: topic,
                    label: label.clone(),
                    metrics: vec![metric.id.clone()],
                    ..Block::default()
                });
            }
        }
    }
    blocks
}

struct Drawing<'a> {
    graph: &'a Graph,
    results: &'a Results,
}

impl Drawing<'_> {
    fn metric(&self, id: &str) -> Option<(&Metric, &MetricResult)> {
        let metric = self.graph.metrics.iter().find(|metric| metric.id == id)?;
        Some((metric, self.results.metrics.get(id)?))
    }

    fn flips(&self, id: &str) -> bool {
        self.results.break_test.iter().any(|test| test.id == id && test.flips_answer)
    }

    fn card(&self, block: &Block, is_open: bool) -> Card {
        let found: Vec<_> = block.metrics.iter().filter_map(|id| self.metric(id)).collect();
        let headline = block.headline.as_ref().and_then(|id| self.metric(id)).or(found.last().copied());
        let body = match headline {
            Some((metric, result)) if !is_open => {
                let mut counts = [0; 3];
                for (_, result) in &found {
                    counts[kind_number(result.kind)] += 1;
                }
                let range = match &result.periods[..] {
                    [only] if metric.unit != "yes/no" => only.spread.as_ref().map(|spread| {
                        let (low, high) = (spread.percentile_10, spread.percentile_90);
                        format!("80% range: {}", format::pair(low, high, &metric.unit, " to "))
                    }),
                    _ => None,
                };
                let name = (metric.name != block.label).then(|| metric.name.clone());
                Body::Closed { name, value: over_time(metric, result), range, counts }
            }
            _ => Body::Open(found.iter().map(|(metric, result)| self.row(metric, result)).collect()),
        };
        Card {
            id: block.id.clone(),
            label: block.label.clone(),
            metrics: block.metrics.clone(),
            body,
            can_change_answer: block.metrics.iter().filter(|id| self.flips(id)).count(),
        }
    }

    fn row(&self, metric: &Metric, result: &MetricResult) -> Row {
        Row {
            target: ("metric", metric.id.clone()),
            kind: Some(result.kind),
            name: metric.name.clone(),
            value: over_time(metric, result),
            can_change_answer: self.flips(&metric.id),
        }
    }

    /// The cases with their weights, and what each says about the metric that the view chose.
    fn cases_card(&self) -> Card {
        let shown = self.graph.view.as_ref().and_then(|view| view.cases_show.as_ref());
        let shown = shown.and_then(|id| self.metric(id));
        let by_case = |case: usize| {
            let (metric, result) = shown?;
            let value = *result.periods.first()?.by_case.as_ref()?.get(case)?;
            Some(format::value(value, &metric.unit))
        };
        let events = self.graph.events.iter().map(|event| Row {
            target: ("event", event.id.clone()),
            kind: None,
            name: event.name.clone(),
            value: format!("{} yes", format::value(event.probability, "chance")),
            can_change_answer: self.flips(&event.id),
        });
        let cases = self.results.cases.iter().enumerate().map(|(number, case)| {
            let weight = format::value(case.weight, "chance");
            Row {
                target: ("case", case.id.clone()),
                kind: None,
                name: case.name.clone(),
                value: by_case(number).map_or(weight.clone(), |value| format!("{value} at {weight}")),
                can_change_answer: false,
            }
        });
        let rows: Vec<Row> = events.chain(cases).collect();
        Card {
            id: CASES.into(),
            label: shown.map_or("Cases".into(), |(metric, _)| format!("Cases: {}", metric.name)),
            metrics: Vec::new(),
            can_change_answer: rows.iter().filter(|row| row.can_change_answer).count(),
            body: Body::Open(rows),
        }
    }

    /// Lines between cards, each with the largest swing of any assumption that acts through it.
    fn links(&self, blocks: &[Block]) -> BTreeMap<(usize, usize), f64> {
        let metrics = &self.results.metrics;
        let block_of: BTreeMap<&str, usize> = blocks
            .iter()
            .enumerate()
            .flat_map(|(number, block)| block.metrics.iter().map(move |id| (id.as_str(), number)))
            .collect();
        let mut carried: BTreeMap<&str, f64> = metrics.keys().map(|id| (id.as_str(), 0.0)).collect();
        for test in &self.results.break_test {
            if let Some(swing) = carried.get_mut(test.id.as_str()) {
                *swing = swing.max(test.swing);
            }
        }
        let mut decides: BTreeSet<&str> =
            self.results.decision.iter().map(|decision| decision.metric.as_str()).collect();
        // Metrics can feed each other through earlier periods, so repeat until nothing changes.
        loop {
            let mut has_changed = false;
            for (id, metric) in metrics {
                for input in metric.inputs.iter().filter(|input| metrics.contains_key(*input)) {
                    if carried[input.as_str()] > carried[id.as_str()] {
                        carried.insert(id, carried[input.as_str()]);
                        has_changed = true;
                    }
                    has_changed |= decides.contains(id.as_str()) && decides.insert(input);
                }
            }
            if !has_changed {
                break;
            }
        }
        let mut links = BTreeMap::new();
        let mut add = |from: usize, to: usize, swing: f64| {
            if from != to {
                let link = links.entry((from, to)).or_insert(0.0);
                *link = swing.max(*link);
            }
        };
        for (id, metric) in metrics {
            let Some(to) = block_of.get(id.as_str()) else { continue };
            for input in metric.inputs.iter().filter(|input| metrics.contains_key(*input)) {
                let swing = if decides.contains(id.as_str()) { carried[input.as_str()] } else { 0.0 };
                if let Some(from) = block_of.get(input.as_str()) {
                    add(*from, *to, swing);
                }
            }
            if metric.averages_over_cases && !self.graph.cases.is_empty() {
                let events = self.results.break_test.iter().filter(|test| test.is_event);
                add(blocks.len(), *to, events.map(|test| test.swing).fold(0.0, f64::max));
            }
        }
        links
    }

    fn header(&self) -> String {
        let mut svg = String::new();
        text(&mut svg, MARGIN, 46.0, "heading", &self.graph.title);
        let mut line = format!("As of {}", self.graph.as_of);
        if let Some((decision, (metric, _))) =
            self.results.decision.as_ref().and_then(|d| Some((d, self.metric(&d.metric)?)))
        {
            let word = if decision.is_above { "above" } else { "not above" };
            let [value, limit] = [decision.value, decision.above].map(|v| format::value(v, &metric.unit));
            let _ = write!(line, "  ·  {}: {value}, {word} {limit}", metric.name);
        }
        text(&mut svg, MARGIN, 70.0, "muted", &line);
        let mut x = MARGIN;
        for kind in [ClaimKind::Fact, ClaimKind::Assumption, ClaimKind::Forecast] {
            square(&mut svg, x, 89.0, kind);
            text(&mut svg, x + 14.0, 97.0, "small muted", kind_name(kind));
            x += 30.0 + text_width(kind_name(kind), 11.0);
        }
        warning(&mut svg, x, 87.0);
        let mark = "Can change the answer on its own";
        text(&mut svg, x + 18.0, 97.0, "small muted", mark);
        x += 36.0 + text_width(mark, 11.0);
        let _ = write!(svg, "<path class=\"link\" stroke-width=\"5\" d=\"M{x:.1},93h18\"/>");
        text(&mut svg, x + 28.0, 97.0, "small muted", "Thicker line: moves the answer more");
        svg
    }
}

fn draw_card(svg: &mut String, card: &Card) {
    let Size { width, height } = card.size();
    let _ = write!(
        svg,
        "<g class=\"card\" data-block=\"{}\" data-metrics=\"{}\" tabindex=\"0\" role=\"button\" \
         aria-expanded=\"{}\" aria-label=\"{}\">\
         <rect class=\"box\" width=\"{width}\" height=\"{height}\" rx=\"8\"/>",
        escape(&card.id),
        escape(&card.metrics.join(" ")),
        matches!(card.body, Body::Open(_)),
        escape(&card.label)
    );
    let mut right = width - PADDING;
    if card.can_change_answer > 0 {
        let count = card.can_change_answer.to_string();
        text(svg, right, 24.0, "strong end", &count);
        right -= text_width(&count, 12.0) + 17.0;
        warning(svg, right, 13.0);
    }
    text(svg, PADDING, 24.0, "title", &shorten(&card.label, 13.0, right - PADDING - 8.0));
    match &card.body {
        Body::Closed { name, value, range, counts } => {
            let room = width - 2.0 * PADDING;
            let mut y = 51.0;
            if let Some(name) = name {
                text(svg, PADDING, 43.0, "small muted", &shorten(name, 11.0, room));
                y += 16.0;
            }
            // Half a number would mislead, so a long one gets smaller letters.
            let (class, size) =
                if text_width(value, 20.0) <= room { ("value", 20.0) } else { ("value long", 15.0) };
            text(svg, PADDING, y, class, &shorten(value, size, room));
            if let Some(range) = range {
                text(svg, PADDING, y + 17.0, "small muted", &shorten(range, 11.0, room));
            }
            let mut x = PADDING;
            for (kind, count) in
                [ClaimKind::Fact, ClaimKind::Assumption, ClaimKind::Forecast].iter().zip(counts)
            {
                if *count > 0 {
                    square(svg, x, height - 21.0, *kind);
                    text(svg, x + 12.0, height - 13.0, "small muted", &count.to_string());
                    x += 24.0 + text_width(&count.to_string(), 11.0);
                }
            }
            svg.push_str("</g>");
        }
        Body::Open(rows) => {
            // Rows are their own buttons, so they must not sit inside the card's button.
            svg.push_str("</g>");
            for (number, row) in rows.iter().enumerate() {
                draw_row(svg, row, TITLE_HEIGHT + ROW_HEIGHT * number as f64, width);
            }
        }
    }
}

fn draw_row(svg: &mut String, row: &Row, y: f64, width: f64) {
    let _ = write!(
        svg,
        "<g class=\"row\" data-{}=\"{}\" tabindex=\"0\" role=\"button\" transform=\"translate(0 {y})\">\
         <title>{}</title><rect class=\"hit\" fill=\"transparent\" x=\"4\" width=\"{}\" height=\"{ROW_HEIGHT}\" rx=\"4\"/>",
        row.target.0,
        escape(&row.target.1),
        escape(&row.name),
        width - 8.0
    );
    if let Some(kind) = row.kind {
        square(svg, PADDING, 7.0, kind);
    }
    let name_at = if row.kind.is_some() { PADDING + 14.0 } else { PADDING };
    text(svg, width - PADDING, 15.0, "strong end", &row.value);
    let mut right = width - PADDING - text_width(&row.value, 12.0);
    if row.can_change_answer {
        right -= 18.0;
        warning(svg, right, 4.0);
    }
    text(svg, name_at, 15.0, "", &shorten(&row.name, 12.0, right - name_at - 10.0));
    svg.push_str("</g>");
}

/// One value, or the first and last of several. A yes/no metric shows its chance.
fn over_time(metric: &Metric, result: &MetricResult) -> String {
    match &result.periods[..] {
        [] => String::new(),
        [only] => match &only.spread {
            // The share of draws with a yes says more than the yes or no of the main case.
            Some(spread) if metric.unit == "yes/no" => {
                format!("{} chance", format::value(spread.average, "chance"))
            }
            _ => format::value(only.value, &metric.unit),
        },
        [first, .., last] => format::pair(first.value, last.value, &metric.unit, " → "),
    }
}

fn kind_number(kind: ClaimKind) -> usize {
    match kind {
        ClaimKind::Fact | ClaimKind::Actual => 0,
        ClaimKind::Assumption => 1,
        ClaimKind::Forecast => 2,
    }
}

fn kind_name(kind: ClaimKind) -> &'static str {
    ["Fact", "Assumption", "Forecast"][kind_number(kind)]
}

fn square(svg: &mut String, x: f64, y: f64, kind: ClaimKind) {
    let class = ["fact", "assumption", "forecast"][kind_number(kind)];
    let _ =
        write!(svg, "<rect class=\"{class}\" x=\"{x:.1}\" y=\"{y:.1}\" width=\"8\" height=\"8\" rx=\"2\"/>");
}

/// A triangle with an exclamation mark, 13 units wide. The page's legend uses it too.
const WARNING_MARK: &str = "<defs><g id=\"warning-mark\"><path class=\"warning\" d=\"M6.5 0.8L12.6 11.6H0.4Z\"/>\
     <path class=\"on-warning\" d=\"M5.9 4.2h1.2l-.2 3.8h-.8zM5.9 8.9h1.2v1.2h-1.2z\"/></g></defs>";

fn warning(svg: &mut String, x: f64, y: f64) {
    let _ = write!(svg, "<use href=\"#warning-mark\" x=\"{x:.1}\" y=\"{y:.1}\"/>");
}

fn text(svg: &mut String, x: f64, y: f64, class: &str, content: &str) {
    let _ = write!(svg, "<text x=\"{x:.1}\" y=\"{y:.1}\" class=\"{class}\">{}</text>", escape(content));
}

/// All text comes from agents and web pages, so it must never be read as markup.
fn escape(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            '"' => safe.push_str("&quot;"),
            '\'' => safe.push_str("&#39;"),
            // Characters that XML forbids would make the whole drawing unreadable.
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => safe.push(' '),
            c => safe.push(c),
        }
    }
    safe
}

/// Widths of the characters from space to "~" in Inter SemiBold, in thousandths of the font size.
const WIDTHS: [u16; 95] = [
    252, 321, 523, 644, 650, 1004, 663, 326, 373, 373, 540, 673, 319, 465, 319, 379, 660, 423, 623, 636, 666,
    612, 640, 576, 640, 640, 319, 329, 673, 673, 673, 543, 999, 728, 659, 737, 722, 605, 588, 749, 746, 277,
    580, 703, 565, 922, 759, 769, 645, 773, 652, 650, 660, 736, 728, 1020, 720, 713, 652, 373, 379, 373, 481,
    469, 351, 574, 624, 583, 624, 591, 389, 625, 612, 262, 262, 569, 262, 900, 612, 609, 624, 624, 397, 549,
    353, 612, 587, 839, 569, 588, 566, 455, 359, 455, 673,
];

fn text_width(text: &str, size: f64) -> f64 {
    let width = |c: char| match (c as usize).checked_sub(32).and_then(|place| WIDTHS.get(place)) {
        Some(width) => f64::from(*width),
        // Arrows and wide scripts; too wide is safer than overlapping text.
        None => 1000.0,
    };
    text.chars().map(width).sum::<f64>() * size / 1000.0
}

fn shorten(text: &str, size: f64, room: f64) -> String {
    if text_width(text, size) <= room {
        return text.into();
    }
    let mut width = size;
    let fits = |letter: &char| {
        width += text_width(letter.encode_utf8(&mut [0; 4]), size);
        width <= room
    };
    let short: String = text.chars().take_while(fits).collect();
    format!("{}…", short.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_never_markup() {
        assert_eq!(escape("<b a='1'>&\u{0}"), "&lt;b a=&#39;1&#39;&gt;&amp; ");
    }

    #[test]
    fn long_text_is_shortened_to_fit() {
        let short = shorten("A very long name for a small card", 12.0, 80.0);
        assert!(short.ends_with('…') && text_width(&short, 12.0) <= 80.0, "{short}");
        assert_eq!(shorten("Short", 12.0, 80.0), "Short");
    }

    #[test]
    fn a_long_number_gets_smaller_letters_and_is_never_cut() {
        let drawn = |value: &str| {
            let body =
                Body::Closed { name: Some("Sales".into()), value: value.into(), range: None, counts: [0; 3] };
            let card = Card {
                id: "growth".into(),
                label: "Growth".into(),
                metrics: Vec::new(),
                body,
                can_change_answer: 0,
            };
            let mut svg = String::new();
            draw_card(&mut svg, &card);
            svg
        };
        assert!(drawn("$58.6bn").contains("class=\"value\">$58.6bn<"));
        assert!(drawn("-$361.8bn → -$959.6bn").contains("class=\"value long\">-$361.8bn → -$959.6bn<"));
    }
}
