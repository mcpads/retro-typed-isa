//! Shared placement checks for address and condition cases.
use std::fmt::Debug;
use typed_isa_core::{
    ControlAction, ControlFlow, ControlTarget, DelaySlot, DelaySlotExecution, LocatedPoint,
    ProfileSemantics, StaticSemantics,
};

#[track_caller]
pub(crate) fn decode<P: StaticSemantics>(
    at: &P::AnalysisPoint,
    bytes: &[u8],
) -> (P::Instruction, ProfileSemantics<P>)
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
    let op = decoded.into_instruction();
    let actual = match P::encode_one(&op, &at.code_location()) {
        Ok(actual) => actual,
        Err(e) => panic!("{} {at:?} {op:?}: {e}", P::PROFILE_ID),
    };
    assert_eq!(actual.as_slice(), bytes, "{at:?}");
    (op, facts)
}

#[track_caller]
pub(crate) fn transfer<P: Debug + Eq, I: Debug + Eq, B: Debug + Eq>(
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
pub(crate) fn sequential<P: Debug + Eq, I: Debug + Eq, B: Debug + Eq>(
    flow: ControlFlow<P, I, B>,
    next: P,
) {
    assert_eq!(
        flow,
        ControlFlow {
            action: ControlAction::Continue,
            fallthrough: Some(next),
            delay_slot: None
        }
    );
}

// A pair of inverse codecs could still agree on the wrong operands.
#[track_caller]
pub(crate) fn placed<P: StaticSemantics>(
    at: &P::AnalysisPoint,
    bytes: &[u8],
    expected: P::Instruction,
) -> ProfileSemantics<P>
where
    P::AnalysisPoint: LocatedPoint<CodeLocation = P::CodeLocation>,
{
    let (instruction, facts) = decode::<P>(at, bytes);
    assert_eq!(instruction, expected, "{at:?} {bytes:x?}");
    facts
}
