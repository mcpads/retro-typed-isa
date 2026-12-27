//! Consume the Lean model's case stream. A truncated enumerator must fail.
mod arm;
mod domain;
mod memory;
mod profiles;
use program_analysis::MAX_ALTERNATIVES;
use std::collections::BTreeMap;
use std::io::{self, BufRead};
use std::str::SplitWhitespace;

fn num(fields: &mut SplitWhitespace<'_>) -> u32 {
    fields.next().unwrap().parse().unwrap()
}

fn outputs(fields: &mut SplitWhitespace<'_>) -> Option<Vec<u32>> {
    let count = fields.next().unwrap();
    if count == "-" {
        return None;
    }
    let count = count.parse::<usize>().unwrap();
    assert!(
        (1..=MAX_ALTERNATIVES).contains(&count),
        "invalid finite list"
    );
    Some((0..count).map(|_| num(fields)).collect())
}

fn main() {
    assert_eq!(std::env::args().len(), 1);
    assert_eq!(MAX_ALTERNATIVES, 256, "documented finite-value limit");
    let mut counts = BTreeMap::new();
    let mut lines = io::stdin().lock().lines();
    let mut lost = 0;
    domain::each(|kind, inputs| {
        let line = lines
            .next()
            .unwrap_or_else(|| panic!("missing {kind} {inputs}"))
            .unwrap();
        let mut f = line.split_whitespace();
        assert_eq!(f.next(), Some(kind), "expected {kind} {inputs}");
        let mut received = f.clone();
        assert!(
            inputs
                .split_whitespace()
                .all(|token| received.next() == Some(token)),
            "expected {kind} {inputs}, got {line}"
        );
        *counts.entry(kind).or_insert(0u32) += 1;
        match kind {
            "layout" => memory::layout(&mut f, &line),
            "overlap" => memory::overlap(&mut f, &line),
            "shared" => memory::shared(&mut f, &line),
            "policy" => memory::policy(&mut f, &line),
            "andi" => {
                let imm = num(&mut f);
                let word = num(&mut f);
                let values = outputs(&mut f);
                lost += u32::from(values.is_none());
                profiles::andi(imm.try_into().unwrap(), word, values.as_deref());
            }
            "sh" => {
                let imm = num(&mut f);
                profiles::sh_and(
                    imm.try_into().unwrap(),
                    num(&mut f).try_into().unwrap(),
                    outputs(&mut f).as_deref(),
                );
            }
            "arm" => {
                let field = num(&mut f);
                arm::immediate(field, num(&mut f), num(&mut f), outputs(&mut f).as_deref());
            }
            "frame" => arm::frame(
                num(&mut f),
                num(&mut f),
                num(&mut f),
                num(&mut f),
                num(&mut f),
                f.next().unwrap().parse().unwrap(),
            ),
            "join" => profiles::join(num(&mut f), num(&mut f), outputs(&mut f).as_deref()),
            _ => panic!("unknown case {line}"),
        }
        assert!(f.next().is_none(), "trailing fields in {line}");
    });
    assert_eq!(
        lines.next().transpose().unwrap().as_deref(),
        Some("done"),
        "missing end marker"
    );
    assert!(
        lines.next().is_none(),
        "unexpected data after end of stream"
    );
    println!("Matched Lean cases {counts:?}");
    println!("PS1 and PSP each had {lost} ANDI masks without a finite list");
}
