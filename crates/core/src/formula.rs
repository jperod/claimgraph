//! Reads formulas such as `sales[t-1] * (1 + growth[t])`.
//!
//! Formulas are text, not code, so the same formula runs in Python and in the browser and can be shown to a
//! reader. Plain names refer to a metric with one value; `[t]`, `[t-1]` and `[10]` pick a period on the timeline.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// The metric's only value.
    Only,
    /// Steps from the period being calculated: `[t-1]` is -1.
    Relative(i32),
    /// A fixed position on the timeline: `[10]`.
    Absolute(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    Min,
    Max,
    Exp,
    Ln,
    Sqrt,
    NormalCdf,
    If,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expression {
    Number(f64),
    /// The position on the timeline of the period being calculated.
    Time,
    Metric(String, At),
    Negate(Box<Expression>),
    Binary(Operator, Box<Expression>, Box<Expression>),
    Call(Function, Vec<Expression>),
    Sum {
        metric: String,
        from: At,
        to: At,
    },
    AcrossCases(Box<Expression>),
    GoalSeek {
        change: String,
        target: String,
        equals: String,
        low: f64,
        high: f64,
    },
}

impl Expression {
    /// The expressions directly inside this one.
    pub fn parts(&self) -> Vec<&Self> {
        match self {
            Self::Negate(inner) | Self::AcrossCases(inner) => vec![inner],
            Self::Binary(_, left, right) => vec![left, right],
            Self::Call(_, arguments) => arguments.iter().collect(),
            Self::Number(_) | Self::Time | Self::Metric(..) | Self::Sum { .. } | Self::GoalSeek { .. } => {
                Vec::new()
            }
        }
    }
}

pub const FUNCTIONS: &str = "min, max, clip, sum, exp, ln, sqrt, normal_cdf, if, across_cases and goal_seek";

/// Longer or deeper formulas could use up the browser's stack, and nobody could read them.
const MOST_PARTS: usize = 1000;
const MOST_LEVELS: usize = 50;

pub fn parse(text: &str) -> Result<Expression, String> {
    let tokens = tokenize(text)?;
    if tokens.len() > MOST_PARTS {
        return Err("the formula is too long; split it over several metrics".into());
    }
    let mut parser = Parser { tokens, next: 0, level: 0 };
    let expression = parser.comparison()?;
    match parser.peek() {
        None => Ok(expression),
        Some(token) => Err(format!("did not expect {token} here")),
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Name(String),
    Symbol(&'static str),
}

impl std::fmt::Display for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(n) => write!(f, "{n}"),
            Self::Name(name) => write!(f, "'{name}'"),
            Self::Symbol(symbol) => write!(f, "'{symbol}'"),
        }
    }
}

// Longer symbols come first so that "<=" is not read as "<".
const SYMBOLS: [&str; 15] = ["..", "<=", ">=", "<", ">", "+", "-", "*", "/", "^", "(", ")", "[", "]", ","];

fn tokenize(text: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let length = if first.is_ascii_digit() {
            let digits = number_length(rest);
            let number: f64 = rest[..digits].parse().map_err(|_| format!("can't read number {rest}"))?;
            if !number.is_finite() {
                return Err("it has a number that is too large".into());
            }
            tokens.push(Token::Number(number));
            digits
        } else if first.is_ascii_alphabetic() || first == '_' {
            let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
            tokens.push(Token::Name(rest[..end].into()));
            end
        } else if let Some(symbol) = SYMBOLS.iter().find(|s| rest.starts_with(**s)) {
            tokens.push(Token::Symbol(symbol));
            symbol.len()
        } else {
            return Err(format!("'{first}' is not allowed in a formula"));
        };
        rest = rest[length..].trim_start();
    }
    Ok(tokens)
}

/// Length of the number at the start of `text`. A dot only counts when a digit follows, so "1..10" is a span.
fn number_length(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut end = 0;
    while end < bytes.len() {
        let is_decimal_point = bytes[end] == b'.' && bytes.get(end + 1).is_some_and(u8::is_ascii_digit);
        if !bytes[end].is_ascii_digit() && !is_decimal_point {
            break;
        }
        end += 1;
    }
    end
}

struct Parser {
    tokens: Vec<Token>,
    next: usize,
    /// How many brackets, signs and powers surround the current token.
    level: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.next)
    }

    fn take(&mut self, symbol: &str) -> bool {
        let found = matches!(self.peek(), Some(Token::Symbol(s)) if *s == symbol);
        self.next += usize::from(found);
        found
    }

    fn expect(&mut self, symbol: &str) -> Result<(), String> {
        if self.take(symbol) {
            return Ok(());
        }
        Err(match self.peek() {
            Some(token) => format!("expected '{symbol}' before {token}"),
            None => format!("expected '{symbol}' at the end"),
        })
    }

    fn operator(&mut self, choices: &[(&str, Operator)]) -> Option<Operator> {
        choices.iter().find(|(symbol, _)| self.take(symbol)).map(|(_, operator)| *operator)
    }

    fn comparison(&mut self) -> Result<Expression, String> {
        let left = self.sum_of_terms()?;
        let choices = [
            ("<=", Operator::LessOrEqual),
            (">=", Operator::GreaterOrEqual),
            ("<", Operator::Less),
            (">", Operator::Greater),
        ];
        match self.operator(&choices) {
            Some(operator) => Ok(binary(operator, left, self.sum_of_terms()?)),
            None => Ok(left),
        }
    }

    fn sum_of_terms(&mut self) -> Result<Expression, String> {
        let mut left = self.product()?;
        while let Some(operator) = self.operator(&[("+", Operator::Add), ("-", Operator::Subtract)]) {
            left = binary(operator, left, self.product()?);
        }
        Ok(left)
    }

    fn product(&mut self) -> Result<Expression, String> {
        let mut left = self.signed()?;
        while let Some(operator) = self.operator(&[("*", Operator::Multiply), ("/", Operator::Divide)]) {
            left = binary(operator, left, self.signed()?);
        }
        Ok(left)
    }

    fn signed(&mut self) -> Result<Expression, String> {
        self.level += 1;
        if self.level > MOST_LEVELS {
            return Err("the formula has too many levels; split it over several metrics".into());
        }
        let found = self.signed_part();
        self.level -= 1;
        found
    }

    fn signed_part(&mut self) -> Result<Expression, String> {
        if self.take("-") {
            return Ok(Expression::Negate(Box::new(self.signed()?)));
        }
        let base = self.atom()?;
        if self.take("^") {
            return Ok(binary(Operator::Power, base, self.signed()?));
        }
        Ok(base)
    }

    fn atom(&mut self) -> Result<Expression, String> {
        if self.take("(") {
            let inner = self.comparison()?;
            self.expect(")")?;
            return Ok(inner);
        }
        match self.tokens.get(self.next).cloned() {
            Some(Token::Number(number)) => {
                self.next += 1;
                Ok(Expression::Number(number))
            }
            Some(Token::Name(name)) => {
                self.next += 1;
                if self.take("(") {
                    self.call(&name)
                } else if name == "t" {
                    Ok(Expression::Time)
                } else if self.take("[") {
                    let at = self.position()?;
                    if self.take("..") {
                        return Err("only sum takes a span such as [1..10]".into());
                    }
                    self.expect("]")?;
                    Ok(Expression::Metric(name, at))
                } else {
                    Ok(Expression::Metric(name, At::Only))
                }
            }
            Some(token) => Err(format!("expected a number or a metric before {token}")),
            None => Err("the formula ends too early".into()),
        }
    }

    /// `t`, `t-1`, `t+1`, `10` or `-4`.
    fn position(&mut self) -> Result<At, String> {
        if self.peek() == Some(&Token::Name("t".into())) {
            self.next += 1;
            return Ok(At::Relative(match self.peek() {
                Some(Token::Symbol("+" | "-")) => self.whole_number()?,
                _ => 0,
            }));
        }
        self.whole_number().map(At::Absolute)
    }

    fn whole_number(&mut self) -> Result<i32, String> {
        let sign = if self.take("-") { -1 } else { 1 };
        self.take("+");
        match self.tokens.get(self.next) {
            Some(Token::Number(n)) if n.fract() == 0.0 => {
                self.next += 1;
                Ok(sign * *n as i32)
            }
            _ => Err("expected a whole number inside [ ]".into()),
        }
    }

    fn call(&mut self, name: &str) -> Result<Expression, String> {
        if name == "sum" {
            return self.sum_over_periods();
        }
        let mut arguments = vec![self.comparison()?];
        while self.take(",") {
            arguments.push(self.comparison()?);
        }
        self.expect(")")?;
        let count = arguments.len();
        let wrong_count = |wanted: &str| Err(format!("{name} needs {wanted}, not {count}"));
        let function = match (name, count) {
            ("min", 2..) => Function::Min,
            ("max", 2..) => Function::Max,
            ("exp", 1) => Function::Exp,
            ("ln", 1) => Function::Ln,
            ("sqrt", 1) => Function::Sqrt,
            ("normal_cdf", 1) => Function::NormalCdf,
            ("if", 3) => Function::If,
            ("clip", 3) => {
                let high = arguments.remove(2);
                let raised = Expression::Call(Function::Max, arguments);
                return Ok(Expression::Call(Function::Min, vec![raised, high]));
            }
            ("across_cases", 1) => {
                return Ok(Expression::AcrossCases(Box::new(arguments.remove(0))));
            }
            ("goal_seek", 5) => return goal_seek(&arguments),
            ("min" | "max", _) => return wrong_count("at least 2 values"),
            ("exp" | "ln" | "sqrt" | "normal_cdf" | "across_cases", _) => return wrong_count("1 value"),
            ("if" | "clip", _) => return wrong_count("3 values"),
            ("goal_seek", _) => return wrong_count("5 values"),
            _ => return Err(format!("'{name}' is not a function; use {FUNCTIONS}")),
        };
        Ok(Expression::Call(function, arguments))
    }

    fn sum_over_periods(&mut self) -> Result<Expression, String> {
        let Some(Token::Name(metric)) = self.tokens.get(self.next).cloned() else {
            return Err("sum needs a metric and a span, such as sum(sales[1..10])".into());
        };
        self.next += 1;
        self.expect("[")?;
        let from = self.position()?;
        self.expect("..")?;
        let to = self.position()?;
        self.expect("]")?;
        self.expect(")")?;
        Ok(Expression::Sum { metric, from, to })
    }
}

fn goal_seek(arguments: &[Expression]) -> Result<Expression, String> {
    let metric = |i: usize| match &arguments[i] {
        Expression::Metric(name, At::Only) => Ok(name.clone()),
        _ => Err("goal_seek(change, target, equals, low, high) needs three metric names first"),
    };
    let number = |i: usize| match &arguments[i] {
        Expression::Number(n) => Ok(*n),
        Expression::Negate(inner) => match **inner {
            Expression::Number(n) => Ok(-n),
            _ => Err("goal_seek needs plain numbers for low and high"),
        },
        _ => Err("goal_seek needs plain numbers for low and high"),
    };
    let (low, high) = (number(3)?, number(4)?);
    if low >= high {
        return Err("goal_seek needs low below high".into());
    }
    Ok(Expression::GoalSeek { change: metric(0)?, target: metric(1)?, equals: metric(2)?, low, high })
}

fn binary(operator: Operator, left: Expression, right: Expression) -> Expression {
    Expression::Binary(operator, Box::new(left), Box::new(right))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(n: f64) -> Expression {
        Expression::Number(n)
    }

    #[test]
    fn follows_the_usual_order_of_operations() {
        let expected = binary(
            Operator::Add,
            number(1.0),
            binary(Operator::Multiply, number(2.0), binary(Operator::Power, number(3.0), number(2.0))),
        );
        assert_eq!(parse("1 + 2 * 3 ^ 2").unwrap(), expected);
        assert_eq!(
            parse("-2 ^ 2").unwrap(),
            Expression::Negate(Box::new(binary(Operator::Power, number(2.0), number(2.0))))
        );
    }

    #[test]
    fn reads_periods() {
        let at = |text: &str| match parse(text).unwrap() {
            Expression::Metric(_, at) => at,
            other => panic!("{other:?}"),
        };
        assert_eq!(at("sales"), At::Only);
        assert_eq!(at("sales[t]"), At::Relative(0));
        assert_eq!(at("sales[t - 1]"), At::Relative(-1));
        assert_eq!(at("sales[t+1]"), At::Relative(1));
        assert_eq!(at("sales[-4]"), At::Absolute(-4));
        let sum = Expression::Sum { metric: "sales".into(), from: At::Absolute(1), to: At::Absolute(10) };
        assert_eq!(parse("sum(sales[1..10])").unwrap(), sum);
    }

    #[test]
    fn explains_mistakes() {
        for (text, message) in [
            ("1 +", "the formula ends too early"),
            ("(1 + 2", "expected ')' at the end"),
            ("average(a, b)", "'average' is not a function"),
            ("a = b", "'=' is not allowed in a formula"),
            ("min(a)", "min needs at least 2 values, not 1"),
            ("a[1.5]", "expected a whole number inside [ ]"),
            ("goal_seek(a, b, c, 1, 0)", "goal_seek needs low below high"),
            ("min(level[1..10], 5)", "only sum takes a span such as [1..10]"),
            ("a b", "did not expect 'b' here"),
        ] {
            let error = parse(text).unwrap_err();
            assert!(error.contains(message), "{text}: {error}");
        }
    }
}
