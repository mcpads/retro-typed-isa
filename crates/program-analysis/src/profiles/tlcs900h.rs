//! Toshiba TLCS-900/H CPU manual, pp. 5, 10, 16–22, 42–45 and 89–90.
//! Storage selection comes from the instruction point. Data addresses
//! are truncated to 24 bits only at the bus, never in a pointer update.
use crate::RegisterProfile;
use ::tlcs900h::{
    AnalysisPoint, ImplicitState, Instruction as I, Location as L, MemoryAddress as A,
    OperandSize::{Byte, Long, Word},
    Tlcs900H,
};
mod transfer;
mod view;
pub(crate) use view::{SP, View};

type Value = Option<u32>;
pub(crate) const LAST_BYTE: u32 = 0xff_ffff;

impl RegisterProfile for Tlcs900H {
    inline_encoding!();

    const RETAIN_INSTRUCTIONS: bool = true;
    const MAX_IMAGE_BYTE: u32 = LAST_BYTE;

    fn tracks(l: &L) -> bool {
        // Unbound current/previous selectors can name different storage
        // after an RFP change. Only fixed register identities can persist.
        View::fixed(l).is_some()
            || l.is_flag_bit()
            || matches!(
                l,
                L::Status
                    | L::Flags
                    | L::AlternateFlags
                    | L::Implicit(
                        ImplicitState::RegisterFilePointer | ImplicitState::InterruptMask
                    )
            )
    }

    fn accepts_input(entry: &AnalysisPoint, l: &L, n: u32) -> bool {
        View::input(entry.current_bank, l)
            || (matches!(
                l,
                L::SignFlag | L::ZeroFlag | L::CarryFlag | L::ParityOverflowFlag
            ) && n <= 1)
    }

    fn constant(ins: &I, at: &AnalysisPoint, l: &L, read: impl Fn(&L) -> Value) -> Value {
        let dest = View::fixed(l)?;
        transfer::written(*ins, *at, dest, &read).map(|n| n & dest.mask())
    }

    fn overlapping_constant(
        ins: &I,
        at: &AnalysisPoint,
        l: &L,
        written: &L,
        read: impl Fn(&L) -> Value,
    ) -> Value {
        let tracked = View::fixed(l)?;
        let dest = View::fixed(written)?;
        let value = transfer::written(*ins, *at, dest, &read)?;
        tracked.merge(dest, value, &read)
    }
}

pub(crate) fn stack(read: impl Fn(&L) -> Value) -> Value {
    SP.read(&read)
}

// CPU900H-17–18 describe the adjustment by operand width. Page 43
// gives a separate step field. Require these descriptions to agree.
pub(crate) fn valid_step(a: A, width: u8) -> bool {
    match a {
        A::PreDecrement { step, .. } | A::PostIncrement { step, .. } => step.bytes() == width,
        _ => true,
    }
}

// Calculate the full effective address, shared by LDA and actual operands.
// The PC-relative form is exclusive to LDAR. Its origin is four bytes
// past the instruction start, one byte before the next instruction.
pub(crate) fn address(a: A, at: AnalysisPoint, read: impl Fn(&L) -> Value) -> Value {
    let current = |r| View::current(at.current_bank, r, Long)?.read(&read);
    let extended = |r, size| View::extended(at.current_bank, r, size)?.read(&read);
    Some(match a {
        A::Direct8(n) => n.into(),
        A::Direct16(n) => n.into(),
        A::Direct24(n) => n,
        A::CurrentIndirect(r) => current(r)?,
        A::CurrentDisplacement { base, displacement } => {
            current(base)?.wrapping_add_signed(displacement.into())
        }
        A::Register(r) | A::PostIncrement { register: r, .. } => extended(r, Long)?,
        A::RegisterDisplacement { base, displacement } => {
            extended(base, Long)?.wrapping_add_signed(displacement.into())
        }
        A::IndexedByte { base, index } => {
            extended(base, Long)?.wrapping_add_signed(extended(index, Byte)? as i8 as i32)
        }
        A::IndexedWord { base, index } => {
            extended(base, Long)?.wrapping_add_signed(extended(index, Word)? as i16 as i32)
        }
        A::PreDecrement { register, step } => {
            extended(register, Long)?.wrapping_sub(step.bytes().into())
        }
        A::PcRelative(d) => at.location.wrapping_add(4).wrapping_add_signed(d.into()),
    })
}
