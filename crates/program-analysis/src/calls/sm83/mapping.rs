//! One-input byte transformations inside a counted copy.

use super::{
    CopyLoop, GuardError, Proof,
    guard::{taken, target},
};
use crate::ByteSpan;
use ::sm83::{
    AluOperation::{Cp, Sub, Xor},
    ByteOperand::A,
    IndirectAddress, Instruction as I,
};
use std::{collections::BTreeMap, ops::Range};

use GuardError::{Invalid, MappedByte};

#[derive(Clone, Copy)]
struct Case {
    input: u8,
    a: u8,
    comparison: Option<(u8, u8)>,
}

impl Proof {
    /// Prove one counted HL-to-DE copy using a byte transformation supplied
    /// by the caller. Each iteration starts with an HL postincrement load.
    /// Between it and the store, allow forward branches on CP immediate,
    /// NOP, loading an immediate into A and clearing A by self-XOR or SUB.
    ///
    /// Every input byte must produce its declared value at the same store.
    /// The setup, disjointness, bounds and memory assumptions are those of
    /// [Self::verify_byte_copies]. An incorrect map yields
    /// [GuardError::MappedByte] with an input and two outputs.
    ///
    #[doc = concat!("```rust\n", include_str!("../../../examples/checked_sm83_mapping.rs"), "\n```")]
    pub fn verify_mapped_copy(
        &self,
        interval: Range<u16>,
        source: ByteSpan,
        copy: CopyLoop,
        expected: impl Fn(u8) -> u8,
    ) -> Result<(), GuardError> {
        self.copies(interval, source, &[copy], Some(&expected))
    }

    pub(super) fn mapped_store(
        &self,
        body: Range<u16>,
        expected: &dyn Fn(u8) -> u8,
    ) -> Result<u16, GuardError> {
        let head = body.start;
        let mut steps = self.before.range(body);
        let Some((_, (_, Some(load @ I::LoadAFromIndirect(IndirectAddress::HlIncrement))))) =
            steps.next()
        else {
            return Err(Invalid(head, "expected a postincrement byte load"));
        };
        let mut pending = BTreeMap::<u16, Vec<Case>>::new();
        // All branches must stay strictly forward up to the store,
        // even on infeasible edges.
        pending.insert(
            head + load.encoded_len() as u16,
            (0..=u8::MAX)
                .map(|a| Case {
                    input: a,
                    a,
                    comparison: None,
                })
                .collect(),
        );
        let mut furthest = head;
        for (&pc, (_, op)) in steps {
            let op = op.ok_or(Invalid(pc, "missing byte transformation"))?;
            let cases = pending.remove(&pc).unwrap_or_default();
            if op == I::LoadIndirectFromA(IndirectAddress::De) {
                if furthest > pc || cases.len() != 256 {
                    return Err(Invalid(pc, "a path bypasses the mapped store"));
                }
                for case in cases {
                    let want = expected(case.input);
                    if want != case.a {
                        return Err(MappedByte(pc, case.input, want, case.a));
                    }
                }
                return Ok(pc);
            }
            let next = pc + op.encoded_len() as u16;
            let branch = target(pc, &op);
            if let Some(dest) = branch {
                if dest <= pc {
                    return Err(Invalid(pc, "back edge inside byte transformation"));
                }
                furthest = furthest.max(dest);
            }
            let condition = match op {
                I::JumpIf(cc, _) | I::JumpRelativeIf(cc, _) => Some(cc),
                I::Jump(_)
                | I::JumpRelative(_)
                | I::Nop
                | I::Load8Immediate(A, _)
                | I::AluImmediate(Cp, _)
                | I::Alu8(Xor | Sub, A) => None,
                _ => return Err(Invalid(pc, "unsupported byte transformation")),
            };
            for mut case in cases {
                match op {
                    I::AluImmediate(Cp, n) => case.comparison = Some((case.a, n)),
                    I::Load8Immediate(A, n) => case.a = n,
                    I::Alu8(Xor | Sub, A) => {
                        case.a = 0;
                        case.comparison = None;
                    }
                    _ => {}
                }
                let mut dest = branch.unwrap_or(next);
                if let Some(cc) = condition {
                    let (a, n) = case
                        .comparison
                        .ok_or(Invalid(pc, "missing comparison for byte mapping"))?;
                    if !taken(cc, a, n) {
                        dest = next;
                    }
                }
                pending.entry(dest).or_default().push(case);
            }
        }
        Err(Invalid(head, "missing mapped byte store"))
    }
}
