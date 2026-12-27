use crate::{ByteSpan, Definition, RegisterAnalysis, superh::sh2_text};
use sh2::{Instruction as I, Location::Register as Gpr, Register as R, Sh2};

/// Expected result of a longword read, comparison and indirect jump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sh2LongwordChoice {
    /// Aligned address of the single dynamic MOV.L read.
    pub probe: u32,
    /// Longword compared with the read result.
    pub key: u32,
    /// Destination when the word equals the key.
    pub equal: u32,
    /// Destination for every other word.
    pub different: u32,
}

/// Failure to establish a two-way jump from an SH-2 longword.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Sh2ChoiceError {
    /// Invalid placement, overlap or destination.
    #[error("invalid SH-2 choice placement")]
    Placement,
    /// Unsupported instructions, branch or delay slot.
    #[error("invalid SH-2 choice sequence")]
    Sequence,
    /// Unknown input, constant or register origin.
    #[error("unproved SH-2 choice operand at {0:#010x}")]
    Operand(u32),
    /// Exact observed mapping differs from the independent contract.
    #[error("SH-2 choice expected {expected:#x?}, found {actual:#x?}")]
    Mapping {
        /// Required mapping.
        expected: Sh2LongwordChoice,
        /// Mapping derived from the supplied bytes and instructions.
        actual: Sh2LongwordChoice,
    },
}

impl Sh2LongwordChoice {
    /// Verify a contiguous sequence of PC-relative MOV.L loads and one
    /// register-indirect MOV.L, then CMP/EQ, BT or BF over a literal load,
    /// JMP and a NOP slot. Only general registers other than SP may be written.
    /// Pass the immutable longwords in image byte order. The probe may be the
    /// first word at a destination. Its contents are unconstrained.
    ///
    /// The caller establishes entry outside a slot, normal completion,
    /// register liveness, readable memory, mapping through aliases and the
    /// code at each destination. No other entry or target is inferred.
    #[doc = concat!("\n```rust\n", include_str!("../../examples/checked_sh2_choice.rs"), "\n```")]
    pub fn verify(
        self,
        code: &[(u32, I)],
        literals: &[(u32, [u8; 4])],
    ) -> Result<(), Sh2ChoiceError> {
        use Sh2ChoiceError::*;
        let text = sh2_text(code).ok_or(Placement)?;
        let [
            loads @ ..,
            (cmp, I::CmpEq { rm, rn }),
            (branch, condition),
            (
                replace,
                I::MovLPcRel {
                    rn: replacement, ..
                },
            ),
            (jump, I::Jmp { rm: target }),
            (_, I::Nop),
        ] = code
        else {
            return Err(Sequence);
        };
        if !matches!(condition, I::Bt { .. } | I::Bf { .. })
            || condition.branch_target(*branch) != Some(*jump)
            || replacement != target
            || *target == R::SP
        {
            return Err(Sequence);
        }
        let mut read = None;
        for (i, &(pc, op)) in loads.iter().enumerate() {
            match op {
                I::MovLPcRel { rn, .. }
                    if rn != R::SP
                        && literals
                            .iter()
                            .any(|(at, _)| op.literal_pool_address(pc) == Some(*at)) => {}
                I::MovLLoad { rm, rn } if rn != R::SP && read.is_none() => {
                    read = Some((i, pc, rm, rn))
                }
                _ => return Err(Operand(pc)),
            }
        }
        let (load, pc, base, sample) = read.ok_or(Sequence)?;
        let regs = (0..15).filter_map(R::new).map(Gpr).collect::<Vec<_>>();
        let a = RegisterAnalysis::<Sh2>::analyze_with_literals(code, text.first(), &regs, literals)
            .map_err(|_| Placement)?;
        // The prefix is linear. The join may be discovered before its
        // fallthrough predecessor, so look up that instruction explicitly.
        let guard = loads.len();
        let graph = a.graph();
        let fall = (0..code.len())
            .find(|&i| graph.input_index(i) == Some(guard + 2))
            .ok_or(Sequence)?;
        if graph.input_index(guard) != Some(guard) || graph.input_index(load) != Some(load) {
            return Err(Sequence);
        }
        let probe = a
            .before(load, &Gpr(base))
            .and_then(|v| v.constant)
            .ok_or(Operand(pc))?;
        let key_reg = if *rm == sample {
            *rn
        } else if *rn == sample {
            *rm
        } else {
            return Err(Operand(*cmp));
        };
        let origin = a.before(guard, &Gpr(sample)).ok_or(Operand(*cmp))?;
        if origin.definitions.len() != 1 || !origin.definitions.contains(&Definition::Write(load)) {
            return Err(Operand(*cmp));
        }
        let key = a
            .before(guard, &Gpr(key_reg))
            .and_then(|v| v.constant)
            .ok_or(Operand(*cmp))?;
        let taken = a
            .before(guard, &Gpr(*target))
            .and_then(|v| v.constant)
            .ok_or(Operand(*branch))?;
        let other = a
            .after(fall, &Gpr(*target))
            .and_then(|v| v.constant)
            .ok_or(Operand(*replace))?;
        let actual = Self::from_paths(probe, key, condition, taken, other);
        actual.check_placement(text, literals)?;
        if actual != self {
            return Err(Mapping {
                expected: self,
                actual,
            });
        }
        Ok(())
    }

    // The guard is already known to be BT or BF. Only the fallthrough
    // executes the replacement load.
    fn from_paths(probe: u32, key: u32, condition: &I, taken: u32, other: u32) -> Self {
        let (equal, different) = if matches!(condition, I::Bt { .. }) {
            (taken, other)
        } else {
            (other, taken)
        };
        Self {
            probe,
            key,
            equal,
            different,
        }
    }

    fn check_placement(
        self,
        text: ByteSpan,
        literals: &[(u32, [u8; 4])],
    ) -> Result<(), Sh2ChoiceError> {
        use Sh2ChoiceError::Placement;
        let Self {
            probe,
            equal,
            different,
            ..
        } = self;
        let outside = |address: u32| {
            !(text.first()..=text.last()).contains(&address)
                && !literals.iter().any(|(at, _)| *at == address & !3)
        };
        let data = ByteSpan::new(probe, 4).ok_or(Placement)?;
        if !probe.is_multiple_of(4)
            || data.overlaps(text)
            || !outside(probe)
            || [equal, different]
                .iter()
                .any(|&pc| !pc.is_multiple_of(2) || !outside(pc))
        {
            return Err(Placement);
        }
        Ok(())
    }
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(4)]
fn guard_and_placement() {
    let bt: bool = kani::any();
    let condition = if bt {
        I::Bt { disp: 0 }
    } else {
        I::Bf { disp: 0 }
    };
    let key: u32 = kani::any();
    let sample: u32 = kani::any();
    let probe: u32 = kani::any();
    let taken: u32 = kani::any();
    let other: u32 = kani::any();
    let choice = Sh2LongwordChoice::from_paths(probe, key, &condition, taken, other);
    assert_eq!(choice.probe, probe);
    assert_eq!(choice.key, key);
    let dest = if sample == choice.key {
        choice.equal
    } else {
        choice.different
    };
    assert_eq!(dest, if bt == (sample == key) { taken } else { other });

    // Compare complete byte intervals with the halfword and longword
    // start checks under the decoder's text and literal alignments.
    let pc: u32 = kani::any();
    let width: u32 = kani::any();
    let literal: u32 = kani::any();
    let end = u64::from(pc) + u64::from(width);
    kani::assume(pc % 2 == 0 && width % 2 == 0 && width > 0 && end <= 1 << 32 && literal % 4 == 0);
    let free = |address: u32, length: u64| {
        let start = u64::from(address);
        let stop = start + length;
        let pool = u64::from(literal);
        start % length == 0
            && stop <= 1 << 32
            && (start >= end || stop <= u64::from(pc))
            && (start >= pool + 4 || stop <= pool)
    };
    let text = ByteSpan::new(pc, width).unwrap();
    let got = choice.check_placement(text, &[(literal, [0; 4])]);
    assert_eq!(
        got.is_ok(),
        free(probe, 4) && free(taken, 2) && free(other, 2)
    );
}
