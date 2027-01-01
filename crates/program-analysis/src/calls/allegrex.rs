//! Scalar ALLEGREX JAL, JALR and JR. The consumer selects the R29/R31
//! convention. No PSX load delay or implicit argument area applies.
use super::{
    Error, Function, Permit, Proof, Store, WordProof,
    architecture::{self, Action, Address, Machine},
    ordinary, verify,
};
use crate::{ByteSpan, RegisterProfile, RegisterValue, RegisterValues};
use ::allegrex::{
    Allegrex, AnalysisPoint, EqualityCondition, GeneralRegister as R,
    ImmediateArithmeticOperation as Imm, Instruction as I,
    Location::{self as L, GeneralRegister as G},
    MemoryOperation as M, MemoryWidth, SemanticError, SpecialRegister, VfpuPrefixState,
};

/// Verify a set of scalar Allegrex functions. Require inactive VFPU
/// prefixes, an aligned R29, JAL or a declared JALR linking R31 and JR
/// through R31. Use an explicit call alignment in bytes. Return false
/// from `allow` for every unproved non-stack store.
pub fn verify_allegrex(
    functions: &[Function<'_, I, L>],
    alignment: u32,
    allow: impl Fn(Store<'_, L>) -> bool,
) -> Result<Proof, Error<SemanticError, L>> {
    verify::<Allegrex>(functions, alignment, &[], None, |s| ordinary(allow(s)))
        .map(|proof| proof.graph)
}

/// As [verify_allegrex], with immutable little-endian LW literals and
/// tracked writable LW/SW words. Declare all non-stack write effects.
/// A callback requires an ordinary BEQ against zero and a guarded JALR.
pub fn verify_allegrex_with_words(
    functions: &[Function<'_, I, L>],
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    words: &[u32],
    allow: impl Fn(Store<'_, L>) -> Permit,
) -> Result<WordProof<L>, Error<SemanticError, L>> {
    verify::<Allegrex>(functions, alignment, literals, Some(words), allow)
}

impl Machine for Allegrex {
    fn point(pc: u32) -> AnalysisPoint {
        AnalysisPoint::new(pc, VfpuPrefixState::inactive())
    }
    fn admits(i: &I, at: &AnalysisPoint) -> bool {
        match i {
            I::Memory {
                operation: M::LoadLinked | M::StoreConditional,
                ..
            } => false,
            I::EqualityBranch { .. } | I::SignBranch { link: false, .. } | I::Jump { .. } => true,
            I::JumpRegister { source, link } => {
                *source != R::ZERO && matches!(link, None | Some(R::RA))
            }
            _ => Self::slot(i, at),
        }
    }
    const SP: L = G(R::SP);
    const LINK: L = G(R::RA);
    const WIDTH: u32 = 4;
    const LOAD_ABSOLUTE_LITERAL: bool = true;
    fn registers() -> Vec<L> {
        (0..32)
            .map(|i| G(R::new(i).unwrap()))
            .chain([SpecialRegister::Hi, SpecialRegister::Lo].map(L::SpecialRegister))
            .collect()
    }
    fn jump_register(i: &I) -> Option<L> {
        match *i {
            I::JumpRegister { source, link: None } if source != R::RA && source != R::ZERO => {
                Some(G(source))
            }
            _ => None,
        }
    }
    fn is_call(i: &I) -> bool {
        matches!(i, I::Jump { link: true, .. })
    }
    fn call_register(i: &I) -> Option<L> {
        match *i {
            I::JumpRegister {
                source,
                link: Some(R::RA),
            } if source != R::RA && source != R::ZERO => Some(G(source)),
            _ => None,
        }
    }
    fn is_return(i: &I) -> bool {
        matches!(
            i,
            I::JumpRegister {
                source: R::RA,
                link: None
            }
        )
    }
    fn frame(i: &I) -> Option<Action<L>> {
        use Action::*;
        Some(match *i {
            I::ImmediateArithmetic {
                operation: Imm::AddUnsigned,
                destination: R::SP,
                source: R::SP,
                immediate,
            } => Adjust(i32::from(immediate)),
            I::Memory {
                operation,
                base: R::SP,
                register: r,
                ..
            } => match operation {
                M::StoreWord => Word(G(r)),
                M::LoadWord if r != R::SP => Word(G(r)),
                M::StoreByte | M::StoreHalfword => Part,
                M::LoadByte | M::LoadByteUnsigned | M::LoadHalfword | M::LoadHalfwordUnsigned
                    if r != R::SP =>
                {
                    Part
                }
                _ => return None,
            },
            _ => return None,
        })
    }
    fn memory(l: &L, values: &RegisterValues<L>) -> Option<Address> {
        let L::Memory(m) = l else { return None };
        let base = G(m.address.base);
        Some(
            if base == Self::SP
                && let MemoryWidth::Known(width) = m.width
            {
                Address::Stack {
                    displacement: i32::from(m.address.offset),
                    width,
                }
            } else if values.get(&base).offset_from(&Self::SP).is_some() {
                Address::Alias
            } else {
                Address::Other
            },
        )
    }
    fn span(l: &L, values: &RegisterValues<L>) -> Option<ByteSpan> {
        let L::Memory(m) = l else { return None };
        // A merge on this scalar subset stays in the containing word.
        let width = match m.width {
            MemoryWidth::Known(n) => n,
            MemoryWidth::Merge(_) => 1,
        };
        architecture::span(
            values.get(&G(m.address.base)),
            i32::from(m.address.offset),
            width,
        )
    }
    fn store_bytes(l: &L, span: Option<ByteSpan>) -> Option<ByteSpan> {
        use typed_isa_core::ByteSelection::{Contiguous, From, Through};
        let L::Memory(m) = l else { return None };
        match (m.width, m.selection) {
            (MemoryWidth::Known(_), Contiguous) => span,
            (MemoryWidth::Merge(4), Through { element_bytes: 1 }) => {
                Some(architecture::merge_bytes(span?, true))
            }
            (MemoryWidth::Merge(4), From { element_bytes: 1 }) => {
                Some(architecture::merge_bytes(span?, false))
            }
            _ => None,
        }
    }
    fn word_operand(i: &I) -> Option<L> {
        match *i {
            I::Memory {
                operation: M::StoreWord | M::LoadWord,
                register,
                ..
            } => Some(G(register)),
            _ => None,
        }
    }
    fn field_address(
        i: &I,
        operand: L,
        memory: &L,
        values: &RegisterValues<L>,
    ) -> Option<RegisterValue<L>> {
        let L::Memory(m) = memory else { return None };
        (Some(operand) == Self::word_operand(i)).then(|| {
            values
                .get(&G(m.address.base))
                .add_signed(i32::from(m.address.offset))
        })
    }
    #[cfg(feature = "field-routines")]
    fn field_delta(i: &I, operand: L) -> Option<i32> {
        match *i {
            I::ImmediateArithmetic {
                operation: Imm::AddUnsigned,
                source,
                destination,
                immediate,
            } if source == destination && operand == G(source) => Some(i32::from(immediate)),
            I::Nop => Some(0),
            _ => None,
        }
    }
    fn tests_zero(_: &I, _: L) -> bool {
        false
    }
    fn branches_on_zero(i: &I, r: L, _: bool) -> bool {
        matches!(
            *i,
            I::EqualityBranch {
                condition: EqualityCondition::Equal, likely: false, left, right, ..
            } if (left == R::ZERO && r == G(right)) || (right == R::ZERO && r == G(left))
        )
    }
    fn unsigned_load(i: &I) -> Option<(L, u32)> {
        let I::Memory {
            operation,
            register,
            ..
        } = *i
        else {
            return None;
        };
        let max = match operation {
            M::LoadByteUnsigned => 0xff,
            M::LoadHalfwordUnsigned => 0xffff,
            _ => return None,
        };
        (register != R::ZERO).then_some((G(register), max))
    }
}
