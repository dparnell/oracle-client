//! `BREAK` and `COMPUTE`: where a report is divided, and which sums are shown there.
use crate::app::SqlPlus;
use crate::format::{general_float, general_number};
use crate::lexer::{Keyword, Words};
use crate::message::{sp2, Outcome};
use oraclient::{Number, Value};
use std::cmp::Ordering;

/// What a break happens on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BreakOn {
    Report,
    Column(String),
    Row,
}

impl BreakOn {
    /// Whether both name the same event.
    fn answers_to(&self, other: &BreakOn) -> bool {
        match (self, other) {
            (BreakOn::Column(a), BreakOn::Column(b)) => a.eq_ignore_ascii_case(b),
            _ => self == other,
        }
    }

    fn parse(name: &str) -> BreakOn {
        match name.to_ascii_lowercase().as_str() {
            "report" => BreakOn::Report,
            "row" => BreakOn::Row,
            _ => BreakOn::Column(name.to_string()),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            BreakOn::Report => "report",
            BreakOn::Column(name) => name,
            BreakOn::Row => "row",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Break {
    pub on: BreakOn,
    /// Empty lines after the group.
    pub skip: u32,
    pub page: bool,
    /// Whether repeated values are shown.
    pub duplicates: bool,
}

impl Break {
    fn show(&self) -> String {
        let mut text = format!("on {}", self.on.name());
        if self.skip > 0 {
            text += &format!(" skip {}", self.skip);
        }
        if self.page {
            text += " page ";
        }
        text + if self.duplicates { " dup" } else { " nodup" }
    }
}

/// The functions of `COMPUTE`, in the order their lines appear in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Function {
    Average,
    Count,
    Minimum,
    Maximum,
    Number,
    Sum,
    StandardDeviation,
    Variance,
}

impl Function {
    /// Whether the result is a number of rows, to which the format of the column does not apply.
    pub fn counts(self) -> bool {
        matches!(self, Function::Count | Function::Number)
    }
}

const FUNCTIONS: &[(Keyword, Function, &str)] = &[
    (Keyword("avg", 0), Function::Average, "avg"),
    (Keyword("count", 3), Function::Count, "count"),
    (Keyword("minimum", 3), Function::Minimum, "minimum"),
    (Keyword("maximum", 3), Function::Maximum, "maximum"),
    (Keyword("number", 3), Function::Number, "number"),
    (Keyword("sum", 3), Function::Sum, "sum"),
    (Keyword("std", 3), Function::StandardDeviation, "std"),
    (Keyword("variance", 3), Function::Variance, "variance"),
];

fn function(word: &str) -> Option<(Function, &'static str)> {
    FUNCTIONS.iter().find(|(k, ..)| k.matches(word)).map(|&(_, f, name)| (f, name))
}

/// One column's computations on one break.
#[derive(Debug, Clone)]
pub struct Compute {
    /// Functions with the names shown by `COMPUTE` and their labels.
    pub functions: Vec<(Function, &'static str, String)>,
    pub of: String,
    pub on: BreakOn,
}

impl Compute {
    fn show(&self) -> String {
        let functions: Vec<String> = self.functions.iter().map(|(_, name, label)| format!("{name} LABEL '{label}'")).collect();
        format!("COMPUTE {} OF {} ON {}", functions.join(" "), self.of, self.on.name())
    }
}

/// Collects the values of a group.
#[derive(Debug, Clone)]
pub struct Accumulator {
    rows: u64,
    count: u64,
    sum: Number,
    squares: Number,
    least: Option<Value>,
    greatest: Option<Value>,
    /// The column is `BINARY_FLOAT` or `BINARY_DOUBLE`.
    binary: bool,
}

impl Default for Accumulator {
    fn default() -> Accumulator {
        Accumulator {
            rows: 0,
            count: 0,
            sum: Number::zero(),
            squares: Number::zero(),
            least: None,
            greatest: None,
            binary: false,
        }
    }
}

/// Order of two values of the same column.
fn compare(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
        (Value::Float(a), Value::Float(b)) => a.total_cmp(b),
        (Value::Double(a), Value::Double(b)) => a.total_cmp(b),
        (Value::Text(a), Value::Text(b)) => a.cmp(b),
        (Value::Timestamp(a), Value::Timestamp(b)) => a.to_date_wire().cmp(&b.to_date_wire()).then(a.nanos.cmp(&b.nanos)),
        _ => Ordering::Equal,
    }
}

impl Accumulator {
    pub fn add(&mut self, value: &Value) {
        self.rows += 1;
        if matches!(value, Value::Null) {
            return;
        }
        self.count += 1;
        // Dates have no minimum or maximum here, only numbers and texts.
        if matches!(value, Value::Timestamp(_)) {
            return;
        }
        let number = match value {
            Value::Number(n) => Some(n.clone()),
            Value::Float(f) => Number::from_f64(f64::from(*f)).ok(),
            Value::Double(f) => Number::from_f64(*f).ok(),
            _ => None,
        };
        self.binary |= matches!(value, Value::Float(_) | Value::Double(_));
        if let Some(n) = number {
            // Sums beyond the range of NUMBER keep their last value.
            self.sum = self.sum.checked_add(&n).unwrap_or_else(|_| self.sum.clone());
            self.squares = n.checked_mul(&n).and_then(|s| self.squares.checked_add(&s)).unwrap_or_else(|_| self.squares.clone());
        }
        if self.least.as_ref().is_none_or(|l| compare(value, l).is_lt()) {
            self.least = Some(value.clone());
        }
        if self.greatest.as_ref().is_none_or(|g| compare(value, g).is_gt()) {
            self.greatest = Some(value.clone());
        }
    }

    fn variance(&self) -> Option<Number> {
        let n = Number::from(self.count as i64);
        if self.count < 2 {
            return (self.count == 1).then(Number::zero);
        }
        let mean_square = self.sum.checked_mul(&self.sum).ok()?.checked_div(&n).ok()?;
        self.squares.checked_sub(&mean_square).ok()?.checked_div(&Number::from(self.count as i64 - 1)).ok()
    }

    /// Result of a function; `None` if there were no values.
    pub fn result(&self, function: Function) -> Option<Value> {
        let some = |n: Number| Some(if self.binary { Value::Double(n.to_f64()) } else { Value::Number(n) });
        match function {
            Function::Count => Some(Value::Number(Number::from(self.count as i64))),
            Function::Number => Some(Value::Number(Number::from(self.rows as i64))),
            _ if self.count == 0 => None,
            Function::Sum => some(self.sum.clone()),
            Function::Average => some(self.sum.checked_div(&Number::from(self.count as i64)).ok()?),
            Function::Minimum => self.least.clone(),
            Function::Maximum => self.greatest.clone(),
            Function::Variance => some(self.variance()?),
            Function::StandardDeviation => some(self.variance()?.sqrt().ok()?),
        }
    }
}

/// A computed number in the width of its column.
pub fn computed_text(value: &Value, width: usize) -> String {
    match value {
        Value::Number(n) => general_number(n, width),
        Value::Float(f) => general_float(f64::from(*f), true, width),
        Value::Double(f) => general_float(*f, false, width),
        _ => String::new(),
    }
}

impl SqlPlus {
    /// `BREAK [ON {column | ROW | REPORT} [SKIP {n | PAGE}] [DUPLICATES | NODUPLICATES] ...]`
    pub fn break_on(&mut self, args: &str) -> Outcome {
        let mut words = Words::new(args);
        if words.is_empty() {
            if self.breaks.is_empty() {
                return Err(sp2!(15, "no break(s) defined").into());
            }
            let shown: Vec<String> = self.breaks.iter().map(Break::show).collect();
            self.out.message(&format!("break {}\n", shown.join("\n          ")));
            return Ok(());
        }
        let mut list: Vec<Break> = Vec::new();
        while let Some(w) = words.next()? {
            if !["on", "by", "across"].iter().any(|k| w.is(Keyword(k, 0))) {
                return Err(sp2!(16, "break specification must start with ON/BY or ACROSS keyword").into());
            }
            let name = words.next()?.ok_or_else(|| sp2!(17, "missing column name after {} keyword", w.text))?.text;
            let mut b = Break { on: BreakOn::parse(&name), skip: 0, page: false, duplicates: false };
            self.break_actions(&mut b, &mut words)?;
            list.push(b);
        }
        // The report encloses all columns, and each row is within all of them.
        list.sort_by_key(|b| match b.on {
            BreakOn::Report => 0,
            BreakOn::Column(_) => 1,
            BreakOn::Row => 2,
        });
        self.breaks = list;
        Ok(())
    }

    fn break_actions(&mut self, b: &mut Break, words: &mut Words) -> Outcome {
        while let Some(w) = words.peek().filter(|w| !["on", "by", "across"].iter().any(|k| w.is(Keyword(k, 0)))) {
            words.next()?;
            if w.is(Keyword("skip", 3)) {
                if words.accept(Keyword("page", 3)) {
                    b.page = true;
                } else if let Some(n) = words.peek().and_then(|w| w.text.parse().ok()) {
                    words.next()?;
                    b.skip = n;
                }
            } else if w.is(Keyword("page", 3)) {
                b.page = true;
            } else if w.is(Keyword("duplicates", 3)) {
                b.duplicates = true;
            } else if w.is(Keyword("noduplicates", 5)) {
                b.duplicates = false;
            } else {
                return Err(sp2!(158, "unknown BREAK option \"{}\"", w.text).into());
            }
        }
        Ok(())
    }

    /// `COMPUTE [function [LABEL text] ... OF column ... ON {column | REPORT | ROW} ...]`
    pub fn compute(&mut self, args: &str) -> Outcome {
        const LABEL: Keyword = Keyword("label", 3);
        const OF: Keyword = Keyword("of", 0);
        let on = |w: &crate::lexer::Word| w.is(Keyword("on", 0)) || w.is(Keyword("across", 0));
        let mut words = Words::new(args);
        if words.is_empty() {
            if self.computes.is_empty() {
                return Err(sp2!(80, "no COMPUTES currently defined").into());
            }
            for text in self.computes.iter().map(Compute::show).collect::<Vec<_>>() {
                self.out.message(&text);
            }
            return Ok(());
        }
        let mut functions: Vec<(Function, &'static str, String)> = Vec::new();
        loop {
            let Some(w) = words.next()? else { return Err(sp2!(88, "missing ON or OFF keyword").into()) };
            if w.is(OF) {
                break;
            }
            if on(&w) {
                return Err(sp2!(88, "missing OFF keyword").into());
            }
            if w.is(LABEL) {
                let last =
                    functions.last_mut().ok_or_else(|| sp2!(590, "A COMPUTE function must appear before each LABEL keyword"))?;
                last.2 = words.next()?.ok_or_else(|| sp2!(593, "Label text must follow the LABEL keyword"))?.text;
                continue;
            }
            let (f, name) = function(&w.text).ok_or_else(|| sp2!(158, "unknown COMPUTE option \"{}\"", w.text))?;
            if functions.iter().any(|(g, ..)| *g == f) {
                self.report(sp2!(83, "warning: COMPUTE option {name} specified 2 times").into());
            }
            functions.push((f, name, name.to_string()));
        }
        let mut columns = Vec::new();
        loop {
            let w = words.next()?.ok_or_else(|| sp2!(88, "missing ON keyword"))?;
            if on(&w) {
                break;
            }
            columns.push(w.text);
        }
        let mut groups = Vec::new();
        while let Some(w) = words.next()? {
            if on(&w) {
                return Err(sp2!(84, "COMPUTE ON keyword specified already").into());
            }
            groups.push(BreakOn::parse(&w.text));
        }
        for of in &columns {
            for on in &groups {
                self.add_compute(Compute { functions: functions.clone(), of: of.clone(), on: on.clone() });
            }
        }
        Ok(())
    }

    /// Adds a computation. One of the same column on the same break is replaced.
    fn add_compute(&mut self, c: Compute) {
        self.computes.retain(|o| !(o.of.eq_ignore_ascii_case(&c.of) && o.on.answers_to(&c.on)));
        self.computes.push(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(text: &str) -> Value {
        Value::Number(text.parse().unwrap())
    }

    #[test]
    fn accumulators_compute_everything() {
        let mut a = Accumulator::default();
        for v in [number("2"), number("4"), Value::Null, number("9")] {
            a.add(&v);
        }
        for (f, result) in [
            (Function::Sum, "15"),
            (Function::Average, "5"),
            (Function::Count, "3"),
            (Function::Number, "4"),
            (Function::Minimum, "2"),
            (Function::Maximum, "9"),
            (Function::Variance, "13"),
            (Function::StandardDeviation, "3.60555128"),
        ] {
            assert_eq!(computed_text(&a.result(f).unwrap(), 10), result, "{f:?}");
        }
        assert!(Accumulator::default().result(Function::Sum).is_none());
    }
}
