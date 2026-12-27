//! The Rust side enumerates the expected domains. Missing, duplicated,
//! reordered or trailing rows must fail even if all received cases agree.
mod arm;
mod mips;
mod short_pc;
mod superh;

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
struct Case {
    pc: u32,
    field: u32,
    word: u32,
    offset: i32,
    target: Option<u32>,
}

impl Rows {
    fn read(&mut self, key: &'static str, pc: u32, field: u32) -> Case {
        let line = self
            .lines
            .next()
            .expect("truncated address stream")
            .unwrap();
        let mut fields = line.split_whitespace();
        assert_eq!(fields.next(), Some(key), "{line}");
        let mut number = || fields.next().unwrap().parse::<u32>().unwrap();
        assert_eq!((number(), number()), (pc, field), "{line}");
        let word = number();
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

// A pair of inverse codecs could still agree on the wrong operands.
fn placed<P: StaticSemantics>(
    at: &P::AnalysisPoint,
    bytes: &[u8],
    expected: P::Instruction,
) -> ProfileSemantics<P>
where
    P::AnalysisPoint: LocatedPoint<CodeLocation = P::CodeLocation>,
{
    let (decoded, facts) = P::decode_with_semantics(bytes, at)
        .unwrap_or_else(|e| panic!("{} {at:?} {bytes:x?}: {e}", P::PROFILE_ID));
    assert_eq!(decoded.source().as_slice(), bytes, "{at:?}");
    assert_eq!(*decoded.instruction(), expected, "{at:?} {bytes:x?}");
    let actual = P::encode_one(&expected, &at.code_location()).unwrap();
    assert_eq!(actual.as_slice(), bytes, "{at:?}");
    facts
}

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
