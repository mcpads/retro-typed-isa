//! Compare independently enumerated public API results with the Lean stream.
mod alternatives;
mod calls;
mod flow;
mod installation;
mod lanes;
mod transfers;

use program_analysis::MAX_ALTERNATIVES;
use std::{
    collections::BTreeMap,
    io::{self, BufRead},
};

struct Rows {
    lines: io::Lines<io::StdinLock<'static>>,
    counts: BTreeMap<&'static str, usize>,
}

impl Rows {
    fn check(&mut self, tag: &'static str, inputs: &[u32], actual: impl IntoIterator<Item = u32>) {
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
        assert_eq!(
            actual.into_iter().collect::<Vec<_>>(),
            expected.split_whitespace().map(numbers).collect::<Vec<_>>(),
            "{tag} {inputs:?}"
        );
        *self.counts.entry(tag).or_default() += 1;
    }
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--budget"] {
        println!("{MAX_ALTERNATIVES}");
        return;
    }
    assert!(args.is_empty(), "unexpected arguments");
    let mut rows = Rows {
        lines: io::stdin().lock().lines(),
        counts: BTreeMap::new(),
    };
    alternatives::compare(&mut rows);
    transfers::compare(&mut rows);
    lanes::compare(&mut rows);
    flow::compare(&mut rows);
    calls::compare(&mut rows);
    installation::compare(&mut rows);
    assert!(rows.lines.next().is_none(), "trailing rows");
    let total = rows.counts.values().sum::<usize>();
    assert!(total != 0);
    println!("Matched {total} analysis cases {:?}", rows.counts);
}

fn span_fields(
    span: Result<program_analysis::ByteSpan, program_analysis::alignment::Error>,
) -> Vec<u32> {
    use program_analysis::alignment::Error;
    match span {
        Ok(b) => vec![0, b.first(), b.last()],
        Err(Error::Overflow) => vec![1],
        Err(Error::Misaligned { address, alignment }) => vec![2, address, alignment],
        Err(Error::Unresolved) => vec![3],
        Err(e) => panic!("unexpected address error {e}"),
    }
}
