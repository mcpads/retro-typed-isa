//! Bounded sets of correlated register assignments used by whole
//! instruction analyses. Keep byte halves and address components together.
//! After widening, retain only the constants shared by every arrival.
use crate::MAX_ALTERNATIVES;
use std::collections::BTreeSet;

pub(super) type Row = Vec<Option<u32>>;

#[derive(Debug, Default)]
pub(super) struct Rows {
    pub(super) values: BTreeSet<Row>,
    widened: bool,
}

pub(super) fn merge(row: &mut [Option<u32>], incoming: &[Option<u32>]) {
    for (value, other) in row.iter_mut().zip(incoming) {
        if value != other {
            *value = None;
        }
    }
}

impl Rows {
    // Return the new obligation, if any.
    pub(super) fn add(&mut self, mut row: Row) -> Option<Row> {
        if self.widened {
            let previous = self.values.first().unwrap();
            merge(&mut row, previous);
            if row == *previous {
                return None;
            }
            self.values.clear();
        } else if self.values.len() == MAX_ALTERNATIVES && !self.values.contains(&row) {
            for old in &self.values {
                merge(&mut row, old);
            }
            self.values.clear();
            self.widened = true;
        }
        self.values.insert(row.clone()).then_some(row)
    }

    pub(super) fn numbers(&self, j: usize) -> Option<Vec<u32>> {
        let values = self
            .values
            .iter()
            .map(|row| row[j])
            .collect::<Option<BTreeSet<_>>>()?;
        Some(values.into_iter().collect())
    }
}
