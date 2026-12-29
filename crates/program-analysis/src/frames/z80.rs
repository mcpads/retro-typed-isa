//! Zilog UM008011-0816. Track each byte of a saved pair and of
//! each exchange independently. The incoming return word is private
//! to RET. It cannot serve as scratch space for EX (SP),HL.
use super::{Contract, Effect, Error, Machine, Proof, State, Violation};
use crate::profiles::z80::index_bytes;
use ::z80::{
    ByteRegister::{self as R, *},
    Instruction as I, Location as Loc, Register16, SemanticError, StackRegister, Z80,
};
use typed_isa_core::PathStep;

/// Check one normal Z80 subroutine with a two-byte return record.
/// Preserve named byte registers, including alternate and index bytes.
/// Declare each unconditional CALL and RST. Conditional calls and
/// returns, RETI, RETN, arbitrary memory and port effects are unsupported.
pub fn verify(
    code: &[(u16, I)],
    entry: u16,
    contract: &Contract<'_, u16, R>,
) -> Result<Proof, Error<SemanticError>> {
    super::verify::<Z80>(code, entry, contract)
}

/// Locally verified body for [super::verify_calls].
pub type Routine = super::Routine<Z80, R>;

/// Check the same obligations as [verify] and retain the evidence
/// needed to close the direct calls with [super::verify_calls].
pub fn certify(
    code: &[(u16, I)],
    entry: u16,
    contract: &Contract<'_, u16, R>,
) -> Result<Routine, Error<SemanticError>> {
    super::nested::certify::<Z80, Z80>(code, entry, contract)
}

fn pair(r: StackRegister) -> (R, R) {
    match r {
        StackRegister::Bc => (B, C),
        StackRegister::De => (D, E),
        StackRegister::Hl => (H, L),
        StackRegister::Af => (A, F),
    }
}

enum Stack {
    Push,
    Pop,
    Exchange,
}
fn stack(s: &mut State<R>, (hi, lo): (R, R), op: Stack) -> Result<(), Violation> {
    if matches!(op, Stack::Push) {
        s.reserve(2)?
    }
    for (offset, r) in [(0, lo), (1, hi)] {
        let old = s.load(offset, 1)?;
        if !matches!(op, Stack::Pop) {
            s.store(offset, 1, s.get(r))?;
        }
        if !matches!(op, Stack::Push) {
            s.set(r, old);
        }
    }
    if matches!(op, Stack::Pop) {
        s.release(2)?
    }
    Ok(())
}

fn swap(s: &mut State<R>, pairs: &[(R, R)]) {
    for &(a, b) in pairs {
        let old = s.get(a);
        s.set(a, s.get(b));
        s.set(b, old);
    }
}

impl Machine for Z80 {
    type Reg = R;
    type Kind = ();
    const ALIGN: u32 = 1;
    fn stack(_: u16, _: ()) -> super::StackConvention {
        super::StackConvention::Z80
    }
    fn limit(_: u16, _: ()) -> u32 {
        0xffff - 2
    }
    fn domain(_: u16) -> Option<Vec<R>> {
        Some(vec![
            A, F, B, C, D, E, H, L, AlternateA, AlternateF, AlternateB, AlternateC, AlternateD,
            AlternateE, AlternateH, AlternateL, IxHigh, IxLow, IyHigh, IyLow,
        ])
    }
    fn effect(
        _: u16,
        _: (),
        step: &PathStep<'_, Self>,
        s: &mut State<R>,
    ) -> Result<Effect<()>, Violation> {
        match *step.instruction {
            I::Ret => return Ok(Effect::Return),
            I::Call(_) | I::Rst(_) => {
                return Ok(Effect::Call {
                    record: 2,
                    returns: (),
                });
            }
            I::Push(r) => stack(s, pair(r), Stack::Push)?,
            I::Pop(r) => stack(s, pair(r), Stack::Pop)?,
            I::PushIx(i) => stack(s, index_bytes(i), Stack::Push)?,
            I::PopIx(i) => stack(s, index_bytes(i), Stack::Pop)?,
            I::ExSPHL => stack(s, (H, L), Stack::Exchange)?,
            I::ExSpIx(i) => stack(s, index_bytes(i), Stack::Exchange)?,
            I::IncRR(Register16::Sp) => s.release(1)?,
            I::DecRR(Register16::Sp) => s.reserve(1)?,
            I::Exx => swap(
                s,
                &[
                    (B, AlternateB),
                    (C, AlternateC),
                    (D, AlternateD),
                    (E, AlternateE),
                    (H, AlternateH),
                    (L, AlternateL),
                ],
            ),
            I::ExAFAF => swap(s, &[(A, AlternateA), (F, AlternateF)]),
            I::ExDEHL => swap(s, &[(D, H), (E, L)]),
            I::LdRR(to, from) => {
                let (Some(d), Some(r)) = (to.register(), from.register()) else {
                    return Err(Violation::Unsupported);
                };
                s.set(d, s.get(r));
            }
            _ => {
                let facts = step.semantics;
                if facts.may_write::<Self>(&Loc::StackPointer)
                    || facts
                        .location_accesses
                        .iter()
                        .any(|a| matches!(a.location, Loc::Memory { .. } | Loc::Port(_)))
                {
                    return Err(Violation::Unsupported);
                }
                // A write to even one flag overlaps the physical F byte.
                s.forget(|r| facts.may_write::<Self>(&Loc::ByteRegister(r)));
            }
        }
        Ok(Effect::Ordinary)
    }
}
