//! Independent input and result check for each row of a Lean stream.
use std::{
    collections::BTreeMap,
    io::{self, BufRead},
};

pub(crate) struct Rows {
    lines: io::Lines<io::StdinLock<'static>>,
    counts: BTreeMap<&'static str, usize>,
}

impl Rows {
    pub(crate) fn new() -> Self {
        Self {
            lines: io::stdin().lock().lines(),
            counts: BTreeMap::new(),
        }
    }

    pub(crate) fn finish(mut self, group: &str) {
        assert!(self.lines.next().is_none(), "trailing rows");
        let total = self.counts.values().sum::<usize>();
        assert!(total != 0);
        println!("Matched {total} {group} cases {:?}", self.counts);
    }

    pub(crate) fn check(
        &mut self,
        tag: &'static str,
        inputs: &[u32],
        actual: impl IntoIterator<Item = u32>,
    ) {
        assert_eq!(
            actual.into_iter().collect::<Vec<_>>(),
            self.expected(tag, inputs),
            "{tag} {inputs:?}"
        );
    }

    pub(crate) fn expected(&mut self, tag: &'static str, inputs: &[u32]) -> Vec<u32> {
        let line = self
            .lines
            .next()
            .unwrap_or_else(|| panic!("missing {tag} {inputs:?}"))
            .unwrap();
        let (header, expected) = line.split_once('|').expect("missing row separator");
        let mut header = header.split_whitespace();
        assert_eq!(header.next(), Some(tag), "{line}");
        let numbers = |token: &str| token.parse::<u32>().expect("expected a u32");
        assert_eq!(header.map(numbers).collect::<Vec<_>>(), inputs, "{tag}");
        *self.counts.entry(tag).or_default() += 1;
        expected.split_whitespace().map(numbers).collect()
    }
}
