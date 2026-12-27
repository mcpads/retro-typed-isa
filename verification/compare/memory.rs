use super::num;
use program_analysis::{
    ByteSpan,
    alignment::Error,
    bounds::StridedSpan,
    memory::{Policy, Reason, StridedViolation},
};
use std::str::SplitWhitespace;
use typed_isa_core::AccessKind::{Read, Write};

fn table(f: &mut SplitWhitespace<'_>) -> StridedSpan {
    StridedSpan::new(num(f), num(f)..=num(f), num(f), num(f), 1).unwrap()
}

fn span(f: &mut SplitWhitespace<'_>) -> ByteSpan {
    let (first, last) = (num(f), num(f));
    if first == 0 && last == u32::MAX {
        ByteSpan::ALL
    } else {
        ByteSpan::new(first, last - first + 1).unwrap()
    }
}

fn spans(f: &mut SplitWhitespace<'_>) -> Vec<ByteSpan> {
    (0..num(f)).map(|_| span(f)).collect()
}

fn address(f: &mut SplitWhitespace<'_>) -> Option<u32> {
    match f.next().unwrap() {
        "-" => None,
        n => Some(n.parse().unwrap()),
    }
}

pub fn layout(f: &mut SplitWhitespace<'_>, case: &str) {
    let (base, first, last, step, width, alignment) =
        (num(f), num(f), num(f), num(f), num(f), num(f));
    let expected = match f.next().unwrap() {
        "invalid" => Err(Error::InvalidLayout),
        "overflow" => Err(Error::Overflow),
        "misaligned" => Err(Error::Misaligned {
            address: num(f),
            alignment,
        }),
        "ok" => Ok(span(f)),
        _ => panic!("invalid layout result in {case}"),
    };
    let actual = StridedSpan::new(base, first..=last, step, width, alignment);
    assert_eq!(actual.map(StridedSpan::extent), expected, "{case}");
}

pub fn overlap(f: &mut SplitWhitespace<'_>, case: &str) {
    assert_eq!(table(f).first_overlap(span(f)), address(f), "{case}");
}

pub fn shared(f: &mut SplitWhitespace<'_>, case: &str) {
    assert_eq!(table(f).first_shared_byte(table(f)), address(f), "{case}");
}

pub fn policy(f: &mut SplitWhitespace<'_>, case: &str) {
    let transfers = table(f);
    let kind = match f.next().unwrap() {
        "r" => Read,
        "w" => Write,
        _ => panic!("invalid direction in {case}"),
    };
    let grants = spans(f);
    let blocked = spans(f);
    let policy = if kind == Read {
        // A write prohibition never denies a read.
        assert!(blocked.is_empty());
        Policy {
            readable: &grants,
            writable: &[],
            protected: &[ByteSpan::ALL],
        }
    } else {
        Policy {
            readable: &[],
            writable: &grants,
            protected: &blocked,
        }
    };
    let expected = match f.next().unwrap() {
        "ok" => Ok(()),
        "outside" => Err(StridedViolation {
            index: num(f),
            reason: Reason::Outside { bytes: span(f) },
        }),
        "blocked" => Err(StridedViolation {
            index: num(f),
            reason: Reason::Protected {
                region: num(f) as usize,
                address: num(f),
            },
        }),
        _ => panic!("invalid policy result in {case}"),
    };
    assert_eq!(policy.check_strided(kind, transfers), expected, "{case}");
}
