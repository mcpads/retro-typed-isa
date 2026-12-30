//! Profile-specific admission and storage. The CPU still owns encoding,
//! flow, slot legality and the full set of possible register writes.
use crate::RegisterProfile;
use std::{fmt::Debug, hash::Hash};
use typed_isa_core::{LocatedPoint, PathStep};

#[cfg(feature = "r5900")]
mod ee;
#[cfg(feature = "vr4300")]
mod vr;

pub(super) trait Register: Copy + Ord + Debug {
    const EE: bool;
    const SP: Self;
    const RA: Self;
    const ZERO: Self;
    fn at(index: usize) -> Self;
    fn number(self) -> usize;
}

macro_rules! gprs {
    ($reg:ty,$ee:expr) => {
        impl super::Register for $reg {
            const EE: bool = $ee;
            const SP: Self = Self::SP;
            const RA: Self = Self::RA;
            const ZERO: Self = Self::ZERO;
            fn at(index: usize) -> Self {
                Self::new(index as u8).unwrap()
            }
            fn number(self) -> usize {
                self.index().into()
            }
        }
    };
}
use gprs;

pub(super) trait Machine:
    typed_isa_core::InlineEncode
    + RegisterProfile<
        CodeLocation: Copy + Hash + Ord + Into<u64>,
        AnalysisPoint: LocatedPoint<CodeLocation = Self::CodeLocation>,
    >
{
    type Reg: Register;
    fn point(address: Self::CodeLocation) -> Self::AnalysisPoint;
    fn operation(i: &Self::Instruction) -> Option<Op<Self::Reg>>;
    // A GPR access specified in bytes from the least significant end.
    fn gpr(location: &Self::Location) -> Option<(Self::Reg, u8, u8)>;
    // Consult the existing constant rules for a whole, definite scalar write.
    fn fold(
        step: &PathStep<'_, Self>,
        r: Self::Reg,
        read: impl Fn(Self::Reg) -> Option<u64>,
    ) -> Option<u64>;
}

#[derive(Clone, Copy)]
pub(super) enum Data {
    Load(u8, bool), // width, sign extension for sub-doubleword loads
    Store(u8),
}

#[derive(Clone, Copy)]
pub(super) enum CopyMode {
    Scalar,
    // ADDU/ADDIU by zero require a sign-extended input. A zero-count
    // SLL itself performs sign extension on both CPUs.
    Word,
    SignExtend,
    #[cfg(feature = "r5900")]
    Packed,
}

#[derive(Clone, Copy)]
pub(super) enum Op<R> {
    Plain,
    Adjust(i16),
    Copy(R, R, CopyMode),
    Add(R, R, i16),
    Or(R, R, u16),
    Memory(Data, R, i16),
    Call(Option<R>),
    Return,
}

impl<R: Register> Op<R> {
    fn add(dest: R, base: R, n: i16, word: bool) -> Self {
        if dest == R::SP && base == R::SP {
            Self::Adjust(n)
        } else if word && n == 0 {
            Self::Copy(dest, base, CopyMode::Word)
        } else if word {
            Self::Plain
        } else {
            Self::Add(dest, base, n)
        }
    }
    fn copy(dest: R, left: R, right: R, mode: CopyMode) -> Self {
        if right == R::ZERO {
            Self::Copy(dest, left, mode)
        } else if left == R::ZERO {
            Self::Copy(dest, right, mode)
        } else {
            Self::Plain
        }
    }
    fn jump(source: R, link: Option<R>) -> Option<Self> {
        match link {
            None if source == R::RA => Some(Self::Return),
            Some(r) if r == R::RA && source != R::ZERO && source != r => {
                Some(Self::Call(Some(source)))
            }
            _ => None,
        }
    }
}
