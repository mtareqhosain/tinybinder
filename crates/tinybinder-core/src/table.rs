//! CSV and TSV files as a read-only grid: filtered, sorted and paged in Rust.

use std::{cmp::Ordering, collections::HashMap, fs, path::Path};

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::CoreError;

/// Rows read from one file.
const MAX_ROWS: usize = 200_000;

/// Which part of a table to return.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TableQuery {
    /// Terms that must all match, ignoring case: `text`, `"two words"`, `-not`, `/regex/`,
    /// `column:text`, `column=value`, `column!=value`, `column>5`, `>=`, `<`, `<=`.
    pub filter: String,
    /// Column to sort by.
    pub sort: Option<usize>,
    /// Reverse the sort.
    pub descending: bool,
    /// Rows to skip.
    pub offset: usize,
    /// Rows to return.
    pub limit: usize,
}

/// One row with its position in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    /// 1 is the first data row.
    pub number: usize,
    /// Cell values.
    pub cells: Vec<String>,
}

/// A page of a table.
#[derive(Debug, Clone, Serialize)]
pub struct TablePage {
    /// Header row.
    pub columns: Vec<String>,
    /// Requested rows.
    pub rows: Vec<Row>,
    /// Data rows in the file.
    pub total: usize,
    /// Rows left after filtering.
    pub matched: usize,
    /// The file has more rows than are read.
    pub truncated: bool,
    /// Text to mark in the cells.
    pub marks: Vec<Mark>,
    /// Why part of the filter was ignored.
    pub error: Option<String>,
}

/// Text to highlight, in one column or all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mark {
    /// Column index.
    pub column: Option<usize>,
    /// Lowercase text.
    pub text: String,
}

/// Summary of one column over the filtered rows.
#[derive(Debug, Clone, Serialize)]
pub struct ColumnStats {
    /// Column name.
    pub name: String,
    /// Rows counted.
    pub rows: usize,
    /// Empty cells.
    pub empty: usize,
    /// Different non-empty values.
    pub distinct: usize,
    /// Cells that are numbers.
    pub numbers: usize,
    /// Smallest number.
    pub min: Option<f64>,
    /// Largest number.
    pub max: Option<f64>,
    /// Sum of the numbers.
    pub sum: Option<f64>,
    /// Most frequent values with their counts.
    pub top: Vec<(String, usize)>,
}

enum Test {
    Contains(String),
    Equals(String),
    Compare(Ordering, bool, f64),
    Pattern(Regex),
}

struct Condition {
    column: Option<usize>,
    negate: bool,
    test: Test,
}

impl Condition {
    fn matches(&self, row: &[String]) -> bool {
        let hit = |cell: &str| match &self.test {
            Test::Contains(t) => cell.to_lowercase().contains(t),
            Test::Equals(t) => cell.trim().to_lowercase() == *t,
            Test::Compare(side, or_equal, n) => number(cell).is_some_and(|x| {
                let order = x.total_cmp(n);
                order == *side || (*or_equal && order == Ordering::Equal)
            }),
            Test::Pattern(re) => re.is_match(cell),
        };
        let found = match self.column {
            Some(c) => hit(row.get(c).map_or("", String::as_str)),
            None => row.iter().any(|c| hit(c)),
        };
        found != self.negate
    }
}

fn number(cell: &str) -> Option<f64> {
    cell.trim().replace(',', "").parse().ok()
}

/// Splits on spaces, keeping quoted parts together.
fn tokens(filter: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut token = String::new();
    let mut quoted = false;
    for c in filter.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => out.push(std::mem::take(&mut token)),
            c => token.push(c),
        }
    }
    out.push(token);
    out.retain(|t| !t.is_empty());
    out
}

pub(crate) struct Parsed {
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
    truncated: bool,
}

/// The delimiter that appears most in the header line.
fn delimiter(path: &Path, text: &str) -> u8 {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("tsv"))
    {
        return b'\t';
    }
    let header = text.lines().next().unwrap_or_default();
    b";\t,"
        .iter()
        .copied()
        .max_by_key(|&d| header.bytes().filter(|&b| b == d).count())
        .unwrap_or(b',')
}

impl Parsed {
    pub fn read(path: &Path) -> Result<Self, CoreError> {
        let bytes = fs::read(path).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let text = String::from_utf8_lossy(&bytes);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter(path, text))
            .has_headers(false)
            .flexible(true)
            .from_reader(text.as_bytes());
        let mut records = reader.records();
        let parse = |r: Result<csv::StringRecord, csv::Error>| {
            r.map(|r| r.iter().map(str::to_string).collect::<Vec<_>>())
                .map_err(|e| CoreError::Invalid(format!("cannot read table: {e}")))
        };
        let mut columns = records.next().map(parse).transpose()?.unwrap_or_default();
        let mut rows = Vec::new();
        let mut truncated = false;
        for record in records {
            if rows.len() == MAX_ROWS {
                truncated = true;
                break;
            }
            let row = parse(record)?;
            if row.len() > columns.len() {
                columns.resize(row.len(), String::new());
            }
            rows.push(row);
        }
        Ok(Self {
            columns,
            rows,
            truncated,
        })
    }

    fn column(&self, name: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|c| c.trim().eq_ignore_ascii_case(name.trim()))
    }

    fn conditions(&self, filter: &str) -> (Vec<Condition>, Option<String>) {
        let mut out = Vec::new();
        let mut error = None;
        for token in tokens(filter) {
            let (negate, mut rest) = match token.strip_prefix('-') {
                // "-5" is a number to look for, not an exclusion.
                Some(r) if !r.is_empty() && number(r).is_none() => (true, r),
                _ => (false, token.as_str()),
            };
            let mut column = None;
            let mut op = "";
            // An operator only counts after the name of a real column, so "12:30" stays text.
            if let Some(at) = rest.find([':', '=', '>', '<', '!'])
                && let Some(c) = self.column(&rest[..at])
            {
                let tail = &rest[at..];
                if let Some(found) = ["!=", ">=", "<=", ":", "=", ">", "<"]
                    .into_iter()
                    .find(|o| tail.starts_with(o))
                {
                    column = Some(c);
                    op = found;
                    rest = &tail[found.len()..];
                }
            }
            let lower = rest.to_lowercase();
            let test = match op {
                "=" | "!=" => Test::Equals(lower),
                ">" | ">=" | "<" | "<=" => {
                    let side = if op.starts_with('>') {
                        Ordering::Greater
                    } else {
                        Ordering::Less
                    };
                    match number(rest) {
                        Some(n) => Test::Compare(side, op.ends_with('='), n),
                        None => {
                            error = Some(format!("\"{rest}\" is not a number"));
                            continue;
                        }
                    }
                }
                _ => match rest.strip_prefix('/').and_then(|r| r.strip_suffix('/')) {
                    Some(pattern) if !pattern.is_empty() => {
                        match RegexBuilder::new(pattern).case_insensitive(true).build() {
                            Ok(re) => Test::Pattern(re),
                            Err(_) => {
                                error = Some(format!("invalid pattern: {pattern}"));
                                continue;
                            }
                        }
                    }
                    _ => Test::Contains(lower),
                },
            };
            out.push(Condition {
                column,
                negate: negate != (op == "!="),
                test,
            });
        }
        (out, error)
    }

    /// Indexes of the rows that pass, in the requested order.
    fn select(&self, q: &TableQuery, conditions: &[Condition]) -> Vec<usize> {
        let mut found: Vec<usize> = (0..self.rows.len())
            .filter(|&i| conditions.iter().all(|c| c.matches(&self.rows[i])))
            .collect();
        if let Some(column) = q.sort {
            let cell = |i: usize| self.rows[i].get(column).map_or("", String::as_str).trim();
            found.sort_by(|&a, &b| {
                let (a, b) = (cell(a), cell(b));
                // Empty cells stay last in both directions.
                match (a.is_empty(), b.is_empty()) {
                    (true, true) => Ordering::Equal,
                    (true, false) => Ordering::Greater,
                    (false, true) => Ordering::Less,
                    (false, false) => {
                        let order = compare(a, b);
                        if q.descending { order.reverse() } else { order }
                    }
                }
            });
        }
        found
    }

    pub fn page(&self, q: &TableQuery) -> TablePage {
        let (conditions, error) = self.conditions(&q.filter);
        let found = self.select(q, &conditions);
        let marks = conditions
            .iter()
            .filter(|c| !c.negate)
            .filter_map(|c| match &c.test {
                Test::Contains(t) | Test::Equals(t) if !t.is_empty() => Some(Mark {
                    column: c.column,
                    text: t.clone(),
                }),
                _ => None,
            })
            .collect();
        TablePage {
            marks,
            error,
            columns: self.columns.clone(),
            total: self.rows.len(),
            matched: found.len(),
            truncated: self.truncated,
            rows: found
                .into_iter()
                .skip(q.offset)
                .take(q.limit.min(2000))
                .map(|i| Row {
                    number: i + 1,
                    cells: self.rows[i].clone(),
                })
                .collect(),
        }
    }

    pub fn stats(&self, q: &TableQuery, column: usize) -> Result<ColumnStats, CoreError> {
        let name = self
            .columns
            .get(column)
            .ok_or_else(|| CoreError::Invalid("no such column".into()))?
            .clone();
        let found = self.select(q, &self.conditions(&q.filter).0);
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut numbers = Vec::new();
        let mut empty = 0;
        for &i in &found {
            let cell = self.rows[i].get(column).map_or("", String::as_str).trim();
            if cell.is_empty() {
                empty += 1;
                continue;
            }
            *counts.entry(cell).or_default() += 1;
            numbers.extend(number(cell).filter(|n| n.is_finite()));
        }
        let distinct = counts.len();
        let mut top: Vec<_> = counts.into_iter().collect();
        top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        top.truncate(8);
        Ok(ColumnStats {
            name,
            rows: found.len(),
            empty,
            distinct,
            numbers: numbers.len(),
            min: numbers.iter().copied().reduce(f64::min),
            max: numbers.iter().copied().reduce(f64::max),
            sum: (!numbers.is_empty()).then(|| numbers.iter().sum()),
            top: top.into_iter().map(|(v, n)| (v.to_string(), n)).collect(),
        })
    }

    /// The filtered and sorted rows with the header, separated by `delimiter`.
    pub fn to_csv(&self, q: &TableQuery, delimiter: u8) -> Result<Vec<u8>, CoreError> {
        let failed = |e: String| CoreError::Invalid(format!("cannot write CSV: {e}"));
        let mut writer = csv::WriterBuilder::new()
            .delimiter(delimiter)
            .flexible(true)
            .from_writer(Vec::new());
        writer
            .write_record(&self.columns)
            .map_err(|e| failed(e.to_string()))?;
        for i in self.select(q, &self.conditions(&q.filter).0) {
            writer
                .write_record(&self.rows[i])
                .map_err(|e| failed(e.to_string()))?;
        }
        writer.into_inner().map_err(|e| failed(e.to_string()))
    }
}

/// Numbers first and by value, then text ignoring case.
fn compare(a: &str, b: &str) -> Ordering {
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(x), Ok(y)) => x.total_cmp(&y),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}
