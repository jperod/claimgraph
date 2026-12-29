//! Units such as "USD million", "USD per shop" or "percent".
//!
//! Every value is converted to a plain number of its base unit before any calculation, so 40 percent
//! becomes 0.4 and 3 USD million becomes 3,000,000. Results are converted back for display.

use std::collections::BTreeMap;

/// Powers of each base unit. Percentages, ratios and years have none.
pub type Dimensions = BTreeMap<String, i32>;

#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    pub scale: f64,
    pub dimensions: Dimensions,
}

const PLAIN_WORDS: [&str; 10] =
    ["1", "fraction", "ratio", "times", "year", "years", "points", "yes/no", "chance", "of"];

impl Unit {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut unit = Self { scale: 1.0, dimensions: Dimensions::new() };
        let mut power = 1;
        let mut words = 0;
        for word in text.split_whitespace() {
            words += 1;
            let (word, exponent) = without_exponent(word)?;
            let scale: f64 = match word {
                "per" => {
                    power = -1;
                    continue;
                }
                "percent" | "percentage" => 0.01,
                _ if word.contains('%') => return Err("write 'percent' instead of '%'".into()),
                _ if magnitude(word).is_some() => magnitude(word).unwrap_or(1.0),
                _ if PLAIN_WORDS.contains(&word) => 1.0,
                _ => {
                    *unit.dimensions.entry(singular(word)).or_insert(0) += power * exponent;
                    1.0
                }
            };
            let scale = scale.powi(exponent);
            unit.scale *= if power > 0 { scale } else { 1.0 / scale };
        }
        if words == 0 {
            return Err("the unit is empty".into());
        }
        if !unit.scale.is_normal() {
            return Err("the unit is too large or too small".into());
        }
        unit.dimensions.retain(|_, power| *power != 0);
        Ok(unit)
    }
}

/// "m^2" and "m²" are 2 of "m".
fn without_exponent(word: &str) -> Result<(&str, i32), String> {
    let (base, exponent) = match word.split_once('^') {
        Some((base, digits)) => (base, digits.parse::<u8>().unwrap_or(0).into()),
        None => match (word.strip_suffix('²'), word.strip_suffix('³')) {
            (Some(base), _) => (base, 2),
            (_, Some(base)) => (base, 3),
            _ => (word, 1),
        },
    };
    if base.is_empty() || exponent == 0 {
        return Err(format!("the unit '{word}' can't be read"));
    }
    Ok((base, exponent))
}

pub fn magnitude(word: &str) -> Option<f64> {
    match word {
        "thousand" | "thousands" => Some(1e3),
        "million" | "millions" => Some(1e6),
        "billion" | "billions" => Some(1e9),
        _ => None,
    }
}

/// "shops" becomes "shop", "boxes" becomes "box" and "batteries" becomes "battery". Words with capitals, such as currency codes, stay as they are.
pub fn singular(word: &str) -> String {
    if let Some((_, one)) = UNUSUAL_PLURALS.iter().find(|(many, _)| *many == word) {
        return (*one).into();
    }
    let is_plural = word.len() > 3
        && word.ends_with('s')
        && !word.ends_with("ss")
        && word.chars().all(|c| c.is_lowercase() || c == '-');
    if !is_plural {
        return word.into();
    }
    if let Some(start) = word.strip_suffix("ies").filter(|start| start.len() > 1) {
        return format!("{start}y");
    }
    let takes_es = ["xes", "ches", "shes", "sses"].iter().any(|end| word.ends_with(end));
    word[..word.len() - if takes_es { 2 } else { 1 }].into()
}

const UNUSUAL_PLURALS: [(&str, &str); 14] = [
    ("people", "person"),
    ("children", "child"),
    ("men", "man"),
    ("women", "woman"),
    ("feet", "foot"),
    ("calories", "calorie"),
    ("cookies", "cookie"),
    ("movies", "movie"),
    ("buses", "bus"),
    ("gases", "gas"),
    ("potatoes", "potato"),
    ("tomatoes", "tomato"),
    ("caches", "cache"),
    ("headaches", "headache"),
];

/// "'USD'", "'USD per shop'" or "a plain number", for error messages. What stands between the quotes can be used as a
/// unit.
pub fn describe(dimensions: &Dimensions) -> String {
    let side = |sign: i32| {
        dimensions
            .iter()
            .filter(|(_, power)| power.signum() == sign)
            .map(|(name, power)| match power.abs() {
                1 => name.clone(),
                n => format!("{name}^{n}"),
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    match (side(1), side(-1)) {
        (top, bottom) if top.is_empty() && bottom.is_empty() => "a plain number".into(),
        (top, bottom) if bottom.is_empty() => format!("'{top}'"),
        (top, bottom) if top.is_empty() => format!("'1 per {bottom}'"),
        (top, bottom) => format!("'{top} per {bottom}'"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_and_dimensions() {
        let unit = Unit::parse("USD million").unwrap();
        assert_eq!((unit.scale, describe(&unit.dimensions)), (1e6, "'USD'".into()));
        let unit = Unit::parse("million cups").unwrap();
        assert_eq!((unit.scale, describe(&unit.dimensions)), (1e6, "'cup'".into()));
        assert_eq!(describe(&Unit::parse("USD per cup").unwrap().dimensions), "'USD per cup'");
        let unit = Unit::parse("percent of UK bus trips").unwrap();
        assert_eq!(unit.scale, 0.01);
        assert!(Unit::parse(" ").is_err());
    }

    #[test]
    fn one_thing_and_many_are_the_same_unit() {
        for (one, many) in [
            ("room", "rooms"),
            ("box", "boxes"),
            ("battery", "batteries"),
            ("house", "houses"),
            ("size", "sizes"),
            ("glass", "glasses"),
            ("dish", "dishes"),
            ("person", "people"),
            ("calorie", "calories"),
            ("bus", "buses"),
            ("tie", "ties"),
        ] {
            assert_eq!(singular(many), one);
            assert_eq!(singular(one), one);
        }
        assert_eq!(Unit::parse("USD millions").unwrap(), Unit::parse("USD million").unwrap());
        assert!(Unit::parse("%").unwrap_err().contains("percent"));
    }

    #[test]
    fn a_unit_from_a_message_can_be_typed_in() {
        for (text, described) in [
            ("m^2", "'m^2'"),
            ("m²", "'m^2'"),
            ("m m", "'m^2'"),
            ("m^3 per s^2", "'m^3 per s^2'"),
            ("volunteer hours", "'hour volunteer'"),
            ("1 per m", "'1 per m'"),
            ("volunteer-hours per room", "'volunteer-hour per room'"),
        ] {
            let unit = Unit::parse(text).unwrap();
            assert_eq!(describe(&unit.dimensions), described);
            assert_eq!(Unit::parse(described.trim_matches('\'')).unwrap(), unit);
        }
        assert_eq!(Unit::parse("1").unwrap(), Unit::parse("ratio").unwrap());
        for wrong in ["m^", "m^x", "m^0", "m^-2", "^2"] {
            assert!(Unit::parse(wrong).is_err(), "{wrong}");
        }
    }
}
