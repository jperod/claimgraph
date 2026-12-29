//! Writes a value the way a person would: 56526 "USD million" becomes "$56.5bn".

use crate::units::magnitude;

/// Used by the diagram, the page and the command line, so a number looks the same everywhere.
pub fn value(value: f64, unit: &str) -> String {
    let words: Vec<&str> = unit.split_whitespace().collect();
    let sign = if value < 0.0 { "-" } else { "" };
    let size = value.abs();
    match words[..] {
        ["percent", ..] => format!("{sign}{}%", decimals(size, if size < 10.0 { 2 } else { 1 })),
        ["percentage", "points", ..] => format!("{sign}{} points", decimals(size, 2)),
        ["yes/no", ..] if value == 1.0 => "Yes".into(),
        ["yes/no", ..] if value == 0.0 => "No".into(),
        ["yes/no" | "chance", ..] => format!("{sign}{}%", decimals(size * 100.0, 1)),
        [currency, ref rest @ ..] if is_currency(currency) => {
            let (size, rest) = without_magnitude(size, rest);
            let per = if rest.is_empty() { String::new() } else { format!(" {}", rest.join(" ")) };
            // From 1,000 on, cents only take up room.
            let cents = if size < 999.995 { 2 } else { 0 };
            format!("{sign}{}{}{per}", symbol(currency), compact(size, cents))
        }
        ["1", ref rest @ ..] => format!("{sign}{} {}", decimals(size, 2), rest.join(" ")).trim_end().into(),
        ["ratio" | "times" | "fraction", ..] => format!("{sign}{}", decimals(size, 2)),
        _ => {
            let (size, rest) = without_magnitude(size, &words);
            let is_whole = size.fract() == 0.0;
            let number = compact(size, if size < 100.0 && !is_whole { 2 } else { 0 });
            format!("{sign}{number} {}", rest.join(" "))
        }
    }
}

/// 2.1 of "million cups" is 2,100,000 of "cups".
fn without_magnitude<'a>(size: f64, words: &'a [&'a str]) -> (f64, &'a [&'a str]) {
    match words.split_first().and_then(|(first, rest)| Some((magnitude(first)?, rest))) {
        Some((scale, rest)) => (size * scale, rest),
        None => (size, words),
    }
}

/// Two values that belong together. The unit is written once: "100 to 127 shops", "CHF 5 to 7".
pub fn pair(first: f64, last: f64, unit: &str, between: &str) -> String {
    let (first, last) = (value(first, unit), value(last, unit));
    // "CHF " stands before both numbers. A symbol such as "$" is short enough to repeat.
    let currency = unit.split_whitespace().next().filter(|word| is_currency(word)).map(symbol);
    let shared = currency.filter(|c| c.len() > 3 && first.starts_with(c) && last.starts_with(c));
    let start = shared.map_or(0, |c| c.len());
    let words = |text: &str| text[start..].split_once(' ').map(|(_, words)| words.to_string());
    match (words(&first), words(&last)) {
        // In "-CHF 5" the number comes last, so there is nothing to leave out.
        (Some(a), Some(b)) if a == b && !b.starts_with(|c: char| c.is_ascii_digit()) => {
            format!("{}{between}{}", first[..first.len() - a.len()].trim_end(), &last[start..])
        }
        _ => format!("{first}{between}{}", &last[start..]),
    }
}

fn is_currency(word: &str) -> bool {
    word.len() == 3 && word.chars().all(|c| c.is_ascii_uppercase())
}

fn symbol(currency: &str) -> String {
    match currency {
        "USD" => "$".into(),
        "EUR" => "€".into(),
        "GBP" => "£".into(),
        other => format!("{other} "),
    }
}

fn compact(size: f64, small_decimals: usize) -> String {
    let (size, suffix) = match size {
        // Just below the limit, rounding would write "1,000.0m" instead of "1.00bn".
        s if s >= 0.9995e12 => (s / 1e12, "tn"),
        s if s >= 0.9995e9 => (s / 1e9, "bn"),
        s if s >= 0.9995e6 => (s / 1e6, "m"),
        s => return decimals(s, small_decimals),
    };
    format!("{}{suffix}", decimals(size, if size < 10.0 { 2 } else { 1 }))
}

/// Fixed decimals, with commas between thousands. An exact zero needs no decimals.
fn decimals(size: f64, count: usize) -> String {
    if size == 0.0 {
        return "0".into();
    }
    let text = format!("{size:.count$}");
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut grouped = String::new();
    for (place, digit) in whole.chars().enumerate() {
        if place > 0 && (whole.len() - place).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if fraction.is_empty() { grouped } else { format!("{grouped}.{fraction}") }
}

#[cfg(test)]
mod tests {
    #[test]
    fn writes_the_unit_of_a_pair_once() {
        for (first, last, unit, text) in [
            (100.0, 127.0, "shops", "100 to 127 shops"),
            (-0.65, 2.52, "percentage points", "-0.65 to 2.52 points"),
            (1.0, 2.0, "percent", "1.00% to 2.00%"),
            (5.0, 5.0, "CHF", "CHF 5.00 to 5.00"),
            (-5.0, 5.0, "CHF", "-CHF 5.00 to CHF 5.00"),
            (603.8, 1264.1, "CHF million", "CHF 603.8m to 1.26bn"),
            (3.0, 4.0, "USD per store", "$3.00 to $4.00 per store"),
            (0.0, 1.5, "million stores", "0 to 1.50m stores"),
            (3.0, 4.0, "CHF per store", "CHF 3.00 to 4.00 per store"),
        ] {
            assert_eq!(super::pair(first, last, unit, " to "), text);
        }
    }

    #[test]
    fn writes_values_for_people() {
        for (value, unit, text) in [
            (56_526.0, "USD million", "$56.5bn"),
            (-5_549.0, "USD million", "-$5.55bn"),
            (72.5718, "USD per cup", "$72.57 per cup"),
            (999.99, "CHF", "CHF 999.99"),
            (999.999, "USD", "$1,000"),
            (-17_984.05, "USD", "-$17,984"),
            (8.7812, "percent", "8.78%"),
            (17.83, "percent", "17.8%"),
            (-1.02, "percentage points", "-1.02 points"),
            (0.4886, "chance", "48.9%"),
            (2107.4, "million cups", "2.11bn cups"),
            (2.1, "billion cups", "2.10bn cups"),
            (5.0, "thousand cups", "5,000 cups"),
            (1.8, "ratio", "1.80"),
            (0.5, "1 per m", "0.50 per m"),
            (58.0, "m^2", "58 m^2"),
            (4.27, "years", "4.27 years"),
            (4.0, "years", "4 years"),
            (100.0, "shops", "100 shops"),
            (0.0, "percent", "0%"),
            (1.0, "yes/no", "Yes"),
            (999_999.9, "USD", "$1.00m"),
        ] {
            assert_eq!(super::value(value, unit), text);
        }
    }
}
