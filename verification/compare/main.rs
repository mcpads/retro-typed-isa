//! Consume the Lean model's case stream. A truncated enumerator must fail.
mod arm;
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
    if std::env::args().nth(1).as_deref() == Some("--budget") {
        println!("{MAX_ALTERNATIVES}");
        return;
    }
    let mut counts = BTreeMap::new();
    let mut done = false;
    let mut lost = 0;
    for line in io::stdin().lock().lines() {
        assert!(!done, "unexpected data after end of stream");
        let line = line.unwrap();
        if line == "done" {
            done = true;
            continue;
        }
        let mut f = line.split_whitespace();
        let kind = f.next().unwrap();
        let ordinal = counts.entry(kind.to_owned()).or_insert(0u32);
        match kind {
            "layout" => memory::layout(&mut f, &line),
            "overlap" => memory::overlap(&mut f, &line),
            "shared" => memory::shared(&mut f, &line),
            "policy" => memory::policy(&mut f, &line),
            "andi" => {
                let imm = num(&mut f);
                assert_eq!(imm, *ordinal);
                let word = num(&mut f);
                let values = outputs(&mut f);
                lost += u32::from(values.is_none());
                profiles::andi(imm.try_into().unwrap(), word, values.as_deref());
            }
            "sh" => {
                let imm = num(&mut f);
                assert_eq!(imm, *ordinal);
                profiles::sh_and(
                    imm.try_into().unwrap(),
                    num(&mut f).try_into().unwrap(),
                    outputs(&mut f).as_deref(),
                );
            }
            "arm" => {
                let field = num(&mut f);
                assert_eq!(field, *ordinal);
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
        *ordinal += 1;
        assert!(f.next().is_none(), "trailing fields in {line}");
    }
    assert!(done, "truncated case stream");
    assert_eq!(counts["andi"], 1 << 16);
    assert_eq!(counts["sh"], 1 << 8);
    assert_eq!(counts["arm"], 1 << 12);
    for task in ["layout", "overlap", "shared", "policy", "join", "frame"] {
        assert!(counts.contains_key(task), "no {task} comparisons");
    }
    println!("Matched Lean cases {counts:?}");
    println!("PS1 and PSP each had {lost} ANDI masks without a finite list");
}
