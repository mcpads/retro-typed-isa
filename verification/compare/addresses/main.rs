//! The Rust side enumerates the expected domains. Missing, duplicated,
//! reordered or trailing rows must fail even if all received cases agree.
mod arm;
mod eight_bit;
mod exchange;
mod intel;
mod m68k;
mod mips;
mod power;
mod short_pc;
mod superh;
mod tlcs;
mod v810;
mod vseries;
mod wide_mips;

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::io::{self, BufRead, Lines, StdinLock};
use typed_isa_core::{
    AccessOccurrence, ControlAction, ControlFlow, ControlTarget, DelaySlot, DelaySlotExecution,
    LocatedPoint, ProfileSemantics, ReferenceKind, StaticReference, StaticSemantics,
};

struct Rows {
    lines: Lines<StdinLock<'static>>,
    counts: BTreeMap<&'static str, usize>,
}

#[derive(Debug)]
struct Case<W = u32> {
    pc: W,
    field: u32,
    word: W,
    offset: i32,
    target: Option<W>,
}

impl Rows {
    #[track_caller]
    fn read(&mut self, key: &'static str, pc: u32, field: u32) -> Case {
        self.read_as(key, pc, field)
    }

    #[track_caller]
    fn read_as<W>(&mut self, key: &'static str, pc: W, field: u32) -> Case<W>
    where
        W: Eq + Debug + std::str::FromStr,
        W::Err: Debug,
    {
        let line = self
            .lines
            .next()
            .expect("truncated address stream")
            .unwrap();
        let mut fields = line.split_whitespace();
        assert_eq!(fields.next(), Some(key), "{line}");
        assert_eq!(fields.next().unwrap().parse::<W>().unwrap(), pc, "{line}");
        assert_eq!(
            fields.next().unwrap().parse::<u32>().unwrap(),
            field,
            "{line}"
        );
        let word = fields.next().unwrap().parse().unwrap();
        let offset = fields.next().unwrap().parse().unwrap();
        let target = match fields.next().unwrap() {
            "-" => None,
            n => Some(n.parse().unwrap()),
        };
        assert!(fields.next().is_none(), "{line}");
        *self.counts.entry(key).or_default() += 1;
        Case {
            pc,
            field,
            word,
            offset,
            target,
        }
    }
}

fn bit_cases(width: u32) -> impl Iterator<Item = u32> {
    let mask = u32::MAX >> (32 - width);
    [0, mask]
        .into_iter()
        .chain((0..width).flat_map(move |i| [1 << i, mask ^ (1 << i)]))
}

fn split_fields(high_bits: u32, low_bits: u32) -> impl Iterator<Item = u32> {
    let high = 1 << high_bits;
    let low = 1 << low_bits;
    let edges = (0..high).flat_map(move |i| [i << low_bits, (i << low_bits) | (low - 1)]);
    let sign = 1 << (high_bits + low_bits - 1);
    edges.chain((1..low - 1).flat_map(move |i| [(sign - low) | i, sign | i]))
}

// A pair of inverse codecs could still agree on the wrong operands.
#[track_caller]
fn placed<P: StaticSemantics>(
    at: &P::AnalysisPoint,
    bytes: &[u8],
    expected: P::Instruction,
) -> ProfileSemantics<P>
where
    P::AnalysisPoint: LocatedPoint<CodeLocation = P::CodeLocation>,
{
    // Keep failures at the CPU-specific case even when placement fails
    // before we can compare the decoded operands.
    let (decoded, facts) = match P::decode_with_semantics(bytes, at) {
        Ok(pair) => pair,
        Err(e) => panic!("{} {at:?} {bytes:x?}: {e}", P::PROFILE_ID),
    };
    assert_eq!(decoded.source().as_slice(), bytes, "{at:?}");
    assert_eq!(*decoded.instruction(), expected, "{at:?} {bytes:x?}");
    let actual = match P::encode_one(&expected, &at.code_location()) {
        Ok(actual) => actual,
        Err(e) => panic!("{} {at:?} {expected:?}: {e}", P::PROFILE_ID),
    };
    assert_eq!(actual.as_slice(), bytes, "{at:?}");
    facts
}

#[track_caller]
fn transfer<P: Debug + Eq, I: Debug + Eq, B: Debug + Eq>(
    flow: ControlFlow<P, I, B>,
    target: P,
    fallthrough: Option<P>,
    link: Option<P>,
    slot: Option<P>,
) {
    let target = ControlTarget::Direct(target);
    let action = match link {
        None => ControlAction::Transfer { target },
        Some(return_site) => ControlAction::LinkedTransfer {
            target,
            return_site,
        },
    };
    let delay_slot = slot.map(|point| DelaySlot {
        point,
        execution: DelaySlotExecution::Always,
    });
    assert_eq!(
        flow,
        ControlFlow {
            action,
            fallthrough,
            delay_slot
        }
    );
}

#[track_caller]
fn sequential<P: Debug + Eq, I: Debug + Eq, B: Debug + Eq>(flow: ControlFlow<P, I, B>, next: P) {
    assert_eq!(
        flow,
        ControlFlow {
            action: ControlAction::Continue,
            fallthrough: Some(next),
            delay_slot: None
        }
    );
}

#[track_caller]
fn reference<R: Debug + Eq>(actual: &[StaticReference<R>], target: R, kind: ReferenceKind) {
    assert_eq!(
        actual,
        &[StaticReference {
            target,
            kind,
            occurrence: AccessOccurrence::Always
        }]
    );
}

fn main() {
    let mut rows = Rows {
        lines: io::stdin().lock().lines(),
        counts: BTreeMap::new(),
    };
    mips::compare(&mut rows);
    superh::compare(&mut rows);
    arm::compare(&mut rows);
    short_pc::compare(&mut rows);
    wide_mips::compare(&mut rows);
    exchange::compare(&mut rows);
    v810::compare(&mut rows);
    power::compare(&mut rows);
    eight_bit::compare(&mut rows);
    tlcs::compare(&mut rows);
    m68k::compare(&mut rows);
    vseries::compare(&mut rows);
    intel::compare(&mut rows);
    assert_eq!(
        rows.lines.next().transpose().unwrap().as_deref(),
        Some("done")
    );
    assert!(
        rows.lines.next().is_none(),
        "unexpected data after end of address stream"
    );
    println!(
        "Matched {} address cases {:?}",
        rows.counts.values().sum::<usize>(),
        rows.counts
    );
}
