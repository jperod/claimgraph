//! Places boxes in layers and routes the lines between them.
//!
//! Lines run upwards, from inputs to results. The steps are the usual ones for layered graphs: pick a layer for
//! every box, order each layer so that few lines cross, then move boxes towards the ones they connect to.

pub struct Size {
    pub width: f64,
    pub height: f64,
}

pub struct Line {
    pub from: usize,
    pub to: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: f64,
    pub y: f64,
}

pub struct Layout {
    pub width: f64,
    pub height: f64,
    /// Top left corner of every box.
    pub places: Vec<Place>,
    /// An SVG path for every line, in the order given.
    pub paths: Vec<String>,
}

const GAP_BETWEEN_BOXES: f64 = 28.0;
const GAP_BETWEEN_LAYERS: f64 = 64.0;
/// Room for a line that passes through a layer.
const LINE_WIDTH: f64 = 12.0;
const SWEEPS: usize = 24;

/// A box, or the point where a long line passes through a layer.
struct Item {
    layer: usize,
    width: f64,
    centre: f64,
    below: Vec<usize>,
    above: Vec<usize>,
}

/// `top` is the box that everything leads to. `keep_low` marks boxes that belong at the bottom even when only a
/// high box uses them.
pub fn layout(sizes: &[Size], lines: &[Line], top: Option<usize>, keep_low: &[bool]) -> Layout {
    let layers = assign_layers(sizes.len(), lines, top, keep_low);
    let mut items: Vec<Item> = sizes
        .iter()
        .zip(&layers)
        .map(|(size, layer)| Item {
            layer: *layer,
            width: size.width,
            centre: 0.0,
            below: Vec::new(),
            above: Vec::new(),
        })
        .collect();
    let routes: Vec<Vec<usize>> = lines.iter().map(|line| add_route(&mut items, line)).collect();
    let rows = order_rows(&mut items);
    let width = place_items(&mut items, &rows);

    let row_height = |row: &Vec<usize>| {
        row.iter().filter_map(|item| sizes.get(*item)).map(|size| size.height).fold(0.0, f64::max)
    };
    let heights: Vec<f64> = rows.iter().map(row_height).collect();
    // The last layer is drawn at the top.
    let mut tops = vec![0.0; rows.len()];
    let mut height = 0.0;
    for (row, top) in tops.iter_mut().enumerate().rev() {
        *top = height;
        height += heights[row] + GAP_BETWEEN_LAYERS;
    }
    let bottom_of = |item: usize| match sizes.get(item) {
        Some(size) => tops[items[item].layer] + size.height,
        None => tops[items[item].layer] + heights[items[item].layer],
    };
    let path = |(line, route): (&Line, &Vec<usize>)| {
        let is_upwards = items[line.from].layer < items[line.to].layer;
        draw_path(route, is_upwards, |item| (items[item].centre, tops[items[item].layer], bottom_of(item)))
    };
    Layout {
        width,
        height: (height - GAP_BETWEEN_LAYERS).max(0.0),
        places: (0..sizes.len())
            .map(|i| Place { x: items[i].centre - items[i].width / 2.0, y: tops[items[i].layer] })
            .collect(),
        paths: lines.iter().zip(&routes).map(path).collect(),
    }
}

/// Every box sits one layer above its highest input. Lines that would close a loop are ignored here.
fn assign_layers(count: usize, lines: &[Line], top: Option<usize>, keep_low: &[bool]) -> Vec<usize> {
    let mut inputs = vec![Vec::new(); count];
    for line in lines {
        inputs[line.to].push(line.from);
    }
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        New,
        Open,
        Done,
    }
    fn visit(node: usize, inputs: &mut [Vec<usize>], state: &mut [State], layer: &mut [usize]) {
        state[node] = State::Open;
        inputs[node].retain(|input| state[*input] != State::Open);
        for input in inputs[node].clone() {
            if state[input] == State::New {
                visit(input, inputs, state, layer);
            }
            layer[node] = layer[node].max(layer[input] + 1);
        }
        state[node] = State::Done;
    }
    let mut state = vec![State::New; count];
    let mut layer = vec![0; count];
    // Starting at the top box means that in a loop, the line leaving the top box is the one ignored.
    for node in top.into_iter().chain(0..count) {
        if state[node] == State::New {
            visit(node, &mut inputs, &mut state, &mut layer);
        }
    }
    // Boxes without inputs move up to just below their first use, which keeps their lines short.
    for node in (0..count).filter(|node| inputs[*node].is_empty() && !keep_low[*node]) {
        let first_use = (0..count).filter(|user| inputs[*user].contains(&node)).map(|user| layer[user]).min();
        layer[node] = first_use.map_or(0, |layer| layer.saturating_sub(1));
    }
    layer
}

/// Adds a passing point in every layer between the two ends. Returns all items on the way, lowest first.
fn add_route(items: &mut Vec<Item>, line: &Line) -> Vec<usize> {
    let (low, high) = if items[line.from].layer <= items[line.to].layer {
        (line.from, line.to)
    } else {
        (line.to, line.from)
    };
    let mut route = vec![low];
    for layer in items[low].layer + 1..items[high].layer {
        items.push(Item { layer, width: LINE_WIDTH, centre: 0.0, below: Vec::new(), above: Vec::new() });
        route.push(items.len() - 1);
    }
    route.push(high);
    for pair in route.windows(2) {
        items[pair[0]].above.push(pair[1]);
        items[pair[1]].below.push(pair[0]);
    }
    route
}

/// Orders every layer by the average position of connected items, keeping the order with the fewest crossings.
fn order_rows(items: &mut [Item]) -> Vec<Vec<usize>> {
    let layers = items.iter().map(|item| item.layer + 1).max().unwrap_or(0);
    let mut rows = vec![Vec::new(); layers];
    for (number, item) in items.iter().enumerate() {
        rows[item.layer].push(number);
    }
    let mut position = vec![0.0; items.len()];
    let renumber = |row: &[usize], position: &mut [f64]| {
        for (place, item) in row.iter().enumerate() {
            position[*item] = place as f64 + 0.5 - row.len() as f64 / 2.0;
        }
    };
    rows.iter().for_each(|row| renumber(row, &mut position));
    let mut best = (crossings(items, &rows, &position), rows.clone());
    for sweep in 0..SWEEPS {
        let upwards = sweep % 2 == 0;
        for step in 0..layers {
            let layer = if upwards { step } else { layers - 1 - step };
            let target = |item: &usize| {
                let linked = if upwards { &items[*item].below } else { &items[*item].above };
                mean(linked.iter().map(|other| position[*other])).unwrap_or(position[*item])
            };
            let mut keyed: Vec<_> = rows[layer].iter().map(|item| (target(item), *item)).collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
            rows[layer] = keyed.into_iter().map(|(_, item)| item).collect();
            renumber(&rows[layer], &mut position);
        }
        let count = crossings(items, &rows, &position);
        if count < best.0 {
            best = (count, rows.clone());
        }
    }
    best.1
}

fn crossings(items: &[Item], rows: &[Vec<usize>], position: &[f64]) -> usize {
    let mut count = 0;
    for row in rows {
        let ends: Vec<(f64, f64)> = row
            .iter()
            .flat_map(|item| items[*item].above.iter().map(|other| (position[*item], position[*other])))
            .collect();
        for (i, a) in ends.iter().enumerate() {
            count += ends[i + 1..].iter().filter(|b| (a.0 - b.0) * (a.1 - b.1) < 0.0).count();
        }
    }
    count
}

/// Pulls items towards the ones they connect to, without overlaps. Returns the total width.
fn place_items(items: &mut [Item], rows: &[Vec<usize>]) -> f64 {
    for sweep in 0..SWEEPS {
        for step in 0..rows.len() {
            let row = &rows[if sweep % 2 == 0 { step } else { rows.len() - 1 - step }];
            let wanted: Vec<f64> = row
                .iter()
                .map(|item| {
                    let linked = items[*item].below.iter().chain(&items[*item].above);
                    mean(linked.map(|other| items[*other].centre)).unwrap_or(items[*item].centre)
                })
                .collect();
            let widths: Vec<f64> = row.iter().map(|item| items[*item].width).collect();
            for (item, centre) in row.iter().zip(without_overlaps(&wanted, &widths)) {
                items[*item].centre = centre;
            }
        }
    }
    let left = items.iter().map(|item| item.centre - item.width / 2.0).fold(f64::INFINITY, f64::min);
    let right = items.iter().map(|item| item.centre + item.width / 2.0).fold(f64::NEG_INFINITY, f64::max);
    items.iter_mut().for_each(|item| item.centre -= left);
    if items.is_empty() { 0.0 } else { right - left }
}

/// The centres closest to `wanted` that keep the order and the gaps between neighbours.
fn without_overlaps(wanted: &[f64], widths: &[f64]) -> Vec<f64> {
    // Without the space each item needs, the task is to find the closest rising sequence. Neighbours that would
    // go down are merged into a group at their average.
    let mut offsets = vec![0.0; wanted.len()];
    for i in 1..wanted.len() {
        offsets[i] = offsets[i - 1] + (widths[i - 1] + widths[i]) / 2.0 + GAP_BETWEEN_BOXES;
    }
    let mut groups: Vec<(f64, usize)> = Vec::new();
    for (value, offset) in wanted.iter().zip(&offsets) {
        groups.push((value - offset, 1));
        while let [.., (before, before_count), (last, last_count)] = groups[..]
            && before > last
        {
            let count = before_count + last_count;
            let average = (before * before_count as f64 + last * last_count as f64) / count as f64;
            groups.truncate(groups.len() - 2);
            groups.push((average, count));
        }
    }
    let starts = groups.into_iter().flat_map(|(value, count)| std::iter::repeat_n(value, count));
    starts.zip(&offsets).map(|(start, offset)| start + offset).collect()
}

/// Curves between layers and straight lines through them. `position` gives centre, top and bottom.
fn draw_path(route: &[usize], is_upwards: bool, position: impl Fn(usize) -> (f64, f64, f64)) -> String {
    let mut points: Vec<(f64, f64)> = Vec::new();
    for pair in route.windows(2) {
        let (x1, y1, _) = position(pair[0]);
        let (x2, _, y2) = position(pair[1]);
        let halfway = (y1 + y2) / 2.0;
        points.extend([(x1, y1), (x1, halfway), (x2, halfway), (x2, y2)]);
    }
    if !is_upwards {
        points.reverse();
    }
    let mut path = String::new();
    for (i, (x, y)) in points.iter().enumerate() {
        // Each curve has four points: its start, two that bend it, and its end.
        let command = if i == 0 { "M" } else { ["L", "C", " ", " "][i % 4] };
        path += &format!("{command}{x:.1},{y:.1}");
    }
    path
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, count) = values.fold((0.0, 0), |(sum, count), value| (sum + value, count + 1));
    (count > 0).then(|| sum / f64::from(count))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes(count: usize) -> Vec<Size> {
        (0..count).map(|_| Size { width: 100.0, height: 50.0 }).collect()
    }

    fn lines(pairs: &[(usize, usize)]) -> Vec<Line> {
        pairs.iter().map(|(from, to)| Line { from: *from, to: *to }).collect()
    }

    #[test]
    fn inputs_sit_below_results_and_boxes_never_overlap() {
        let links = lines(&[(0, 2), (1, 2), (2, 3), (0, 3), (4, 3)]);
        let found = layout(&boxes(5), &links, None, &[false; 5]);
        for link in &links {
            assert!(found.places[link.from].y > found.places[link.to].y);
        }
        for a in 0..5 {
            for b in 0..a {
                let (a, b) = (found.places[a], found.places[b]);
                assert!((a.x - b.x).abs() >= 100.0 || (a.y - b.y).abs() >= 50.0);
            }
        }
        let right = found.places.iter().map(|place| place.x + 100.0).fold(0.0, f64::max);
        assert!(found.places.iter().all(|place| place.x >= 0.0) && (right - found.width).abs() < 1e-9);
    }

    #[test]
    fn unused_order_does_not_create_crossings() {
        let found = layout(&boxes(4), &lines(&[(0, 3), (1, 2)]), None, &[false; 4]);
        let is_left = |a: usize, b: usize| found.places[a].x < found.places[b].x;
        assert_eq!(is_left(0, 1), is_left(3, 2));
    }

    #[test]
    fn in_a_loop_between_boxes_the_chosen_one_is_on_top() {
        let found = layout(&boxes(2), &lines(&[(0, 1), (1, 0)]), Some(0), &[false; 2]);
        assert!(found.places[0].y < found.places[1].y);
        assert!(found.paths.iter().all(|path| path.starts_with('M')));
    }
}
