//! WDC W65C816S §§2.7, 7.8.3, 7.10 and table 5-5. Select the
//! accumulator and index widths independently at every visited point.
use super::{Contract, Effect, Error, Machine, Proof, State, Violation};
use ::w65c816::{
    AccumulatorView::{Full, Low},
    AnalysisPoint as P, CodeLocation, CpuMode, Instruction, Location as L, Mnemonic as M,
    RegisterLocation as R,
    ReturnAddressRule::{self as Rule, LongSubroutine, Subroutine},
    SemanticError, W65C816M8X8 as Base, W65C816M8X16, W65C816M16X8, W65C816M16X16, Width,
    WidthState as W,
};
use typed_isa_core::{PathProfile, PathStep};

/// Check one routine starting with the specified M/X and emulation state.
/// The entry selects the register views admitted throughout the contract.
/// Require an original JSR or JSL record, balanced S and the same entry
/// mode on return. An emulation-mode stack must stay on page one.
pub fn verify(
    code: &[(CodeLocation, Instruction)],
    entry: P,
    contract: &Contract<'_, P, R, Rule>,
) -> Result<Proof, Error<SemanticError>> {
    if !matches!(contract.returns, Subroutine | LongSubroutine) {
        return Err(Error::Contract);
    }
    super::verify::<Base>(code, entry, contract)
}

/// Locally verified body for [super::verify_calls].
pub type Routine = super::Routine<Base, R, Rule>;

/// Check the same obligations as [verify] and retain the evidence
/// needed to close the direct calls with [super::verify_calls].
pub fn certify(
    code: &[(CodeLocation, Instruction)],
    entry: P,
    contract: &Contract<'_, P, R, Rule>,
) -> Result<Routine, Error<SemanticError>> {
    if !matches!(contract.returns, Subroutine | LongSubroutine) {
        return Err(Error::Contract);
    }
    super::nested::certify::<Base, Base>(code, entry, contract)
}

fn acc(w: W) -> R {
    R::Accumulator(if w.accumulator == Width::Eight {
        Low
    } else {
        Full
    })
}
fn width(r: R) -> u32 {
    match r {
        R::Accumulator(Full) | R::X(Width::Sixteen) | R::Y(Width::Sixteen) | R::DirectPage => 2,
        _ => 1,
    }
}

// Save an entry identity only for its complete, matching view. Changing
// the width can leave the high byte unrelated to the saved low byte.
fn stack(
    s: &mut State<R>,
    step: &PathStep<'_, Base>,
    dest: Option<R>,
    pull: bool,
) -> Result<(), Violation> {
    let mut memory = step
        .semantics
        .location_accesses
        .iter()
        .filter_map(|a| match &a.location {
            L::Memory(m) => Some(u32::from(m.byte_len())),
            _ => None,
        });
    let bytes = memory.next().ok_or(Violation::Unsupported)?;
    if memory.next().is_some() || !matches!(bytes, 1 | 2) {
        return Err(Violation::Unsupported);
    }
    if pull {
        let r = dest.ok_or(Violation::Unsupported)?;
        let original = s
            .load(0, bytes)?
            .filter(|&v| v == super::state::Value::Entry(r) && bytes == width(r));
        s.set(r, original);
        s.release(bytes)?;
    } else {
        let original = dest.filter(|&r| bytes == width(r)).and_then(|r| s.get(r));
        s.reserve(bytes)?;
        s.store(0, bytes, original)?;
    }
    Ok(())
}

impl Machine for Base {
    type Reg = R;
    type Kind = Rule;
    const ALIGN: u32 = 1;
    fn stack(entry: P, returns: Rule) -> super::StackConvention {
        super::StackConvention::w65c816(
            entry.mode() == Some(CpuMode::Emulation),
            returns == LongSubroutine,
        )
    }
    fn limit(entry: P, returns: Rule) -> u32 {
        let last = if entry.mode() == Some(CpuMode::Emulation) {
            0xff
        } else {
            0xffff
        };
        last - if returns == Subroutine { 2 } else { 3 }
    }
    fn profile(p: &P) -> Result<PathProfile<Self>, SemanticError> {
        Ok(match p.mode().ok_or(SemanticError::UnknownMode)?.widths() {
            W::M8_X8 => PathProfile::of::<Base>(),
            W::M8_X16 => PathProfile::of::<W65C816M8X16>(),
            W::M16_X8 => PathProfile::of::<W65C816M16X8>(),
            W::M16_X16 => PathProfile::of::<W65C816M16X16>(),
        })
    }
    fn domain(entry: P) -> Option<Vec<R>> {
        let w = entry.mode()?.widths();
        Some(vec![
            acc(w),
            R::X(w.index),
            R::Y(w.index),
            R::DataBank,
            R::DirectPage,
        ])
    }
    fn effect(
        entry: P,
        returns: Rule,
        step: &PathStep<'_, Self>,
        s: &mut State<R>,
    ) -> Result<Effect<Rule>, Violation> {
        use M::*;
        let w = entry.mode().ok_or(Violation::Unsupported)?.widths();
        let op = step.instruction.mnemonic;
        match op {
            Jsr => {
                return Ok(Effect::Call {
                    record: 2,
                    returns: Subroutine,
                });
            }
            Jsl => {
                return Ok(Effect::Call {
                    record: 3,
                    returns: LongSubroutine,
                });
            }
            Rts | Rtl => {
                if step.point.mode() != entry.mode()
                    || !matches!((op, returns), (Rts, Subroutine) | (Rtl, LongSubroutine))
                    || (op == Rts && step.point.location().bank() != entry.location().bank())
                {
                    return Err(Violation::Return);
                }
                return Ok(Effect::Return);
            }
            Pha | Pla => stack(s, step, Some(acc(w)), op == Pla)?,
            Phx | Plx => stack(s, step, Some(R::X(w.index)), op == Plx)?,
            Phy | Ply => stack(s, step, Some(R::Y(w.index)), op == Ply)?,
            Phd | Pld => stack(s, step, Some(R::DirectPage), op == Pld)?,
            Phb | Plb => stack(s, step, Some(R::DataBank), op == Plb)?,
            Phk | Php | Pea | Per => stack(s, step, None, false)?,
            Plp | Xce | Wdm => return Err(Violation::Unsupported),
            _ => {
                let facts = step.semantics;
                if facts.may_write::<Self>(&L::Register(R::StackPointer))
                    || facts
                        .location_accesses
                        .iter()
                        .any(|a| matches!(a.location, L::Memory(_)))
                {
                    return Err(Violation::Unsupported);
                }
                // Includes high-byte clearing on SEP #$10, even if a
                // following REP restores the original decode width.
                s.forget(|r| facts.may_write::<Self>(&L::Register(r)));
            }
        }
        Ok(Effect::Ordinary)
    }
}
