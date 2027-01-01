//! Explicit word-stack conventions. Access kinds, widths, alias
//! relations, control edges and load hazards still come from the profiles.

use super::comparison::Comparison;
use crate::{ByteSpan, RegisterProfile, RegisterValue, RegisterValues};
#[cfg(any(feature = "psx-r3000a-core", feature = "sh2-core"))]
use Action::*;
#[cfg(any(feature = "psx-r3000a-core", feature = "sh2-core"))]
use Address::*;
#[cfg(feature = "psx-r3000a-core")]
use psx_r3000a as p;
#[cfg(feature = "sh2-core")]
use sh2 as h;

#[cfg_attr(
    not(any(feature = "sh2-core", feature = "sh4-core")),
    expect(
        dead_code,
        reason = "only SuperH produces Restore, Push and Pop for the shared stack checker"
    )
)]
pub(crate) enum Action<L> {
    Adjust(i32),
    Restore(L),
    Push(L),
    Pop(L),
    Word(L),
    #[cfg(any(feature = "psx-r3000a-core", feature = "allegrex-core"))]
    Part,
}

pub(crate) enum Address {
    Stack { displacement: i32, width: u8 },
    Alias,
    Other,
}

pub(crate) trait Machine:
    typed_isa_core::InlineEncode
    + RegisterProfile<
        CodeLocation = u32,
        AnalysisPoint: typed_isa_core::LocatedPoint<CodeLocation = u32> + Copy,
        Location: Copy,
    >
{
    fn point(pc: u32) -> Self::AnalysisPoint;
    fn admits(_i: &Self::Instruction, _at: &Self::AnalysisPoint) -> bool {
        true
    }
    fn jump_register(i: &Self::Instruction) -> Option<Self::Location>;
    const SP: Self::Location;
    const LINK: Self::Location;
    #[cfg(feature = "field-routines")]
    const TEST_FLAG: Option<Self::Location> = None;
    #[cfg(feature = "field-routines")]
    fn route_op(_: &Self::Instruction) -> super::routes::Op<Self::Location> {
        super::routes::Op::Other
    }
    const WIDTH: u32;
    const LOAD_ABSOLUTE_LITERAL: bool;
    fn registers() -> Vec<Self::Location>;
    fn is_call(i: &Self::Instruction) -> bool;
    fn call_register(i: &Self::Instruction) -> Option<Self::Location>;
    fn is_return(i: &Self::Instruction) -> bool;
    fn frame(i: &Self::Instruction) -> Option<Action<Self::Location>>;
    fn memory(l: &Self::Location, values: &RegisterValues<Self::Location>) -> Option<Address>;
    fn span(l: &Self::Location, values: &RegisterValues<Self::Location>) -> Option<ByteSpan>;
    // The legacy permission check works in aligned-word units. Refine
    // that bound to the bytes actually selected for physical separation.
    fn store_bytes(_l: &Self::Location, span: Option<ByteSpan>) -> Option<ByteSpan> {
        span
    }
    fn word_operand(i: &Self::Instruction) -> Option<Self::Location>;
    fn field_address(
        i: &Self::Instruction,
        operand: Self::Location,
        memory: &Self::Location,
        values: &RegisterValues<Self::Location>,
    ) -> Option<RegisterValue<Self::Location>>;
    /// Only an in-place, non-trapping word add or an inert instruction.
    #[cfg(feature = "field-routines")]
    fn field_delta(i: &Self::Instruction, operand: Self::Location) -> Option<i32>;
    fn tests_zero(i: &Self::Instruction, r: Self::Location) -> bool;
    fn branches_on_zero(i: &Self::Instruction, r: Self::Location, tested: bool) -> bool;
    fn comparison(
        _: &Self::Instruction,
        _: Option<&RegisterValues<Self::Location>>,
    ) -> Option<Comparison<Self::Location>> {
        None
    }
    fn branches_on_set(_: &Self::Instruction, _: Self::Location) -> bool {
        false
    }
    fn unsigned_load(_: &Self::Instruction) -> Option<(Self::Location, u32)> {
        None
    }

    fn status(_: Self::Location) -> bool {
        false
    }
}

#[cfg(feature = "psx-r3000a-core")]
impl Machine for p::PsxR3000A {
    fn point(pc: u32) -> u32 {
        pc
    }
    fn jump_register(i: &p::Instruction) -> Option<p::Location> {
        match *i {
            p::Instruction::Jr { rs } if rs != p::Register::RA => Some(p::Location::Gpr(rs)),
            _ => None,
        }
    }
    const SP: p::Location = p::Location::Gpr(p::Register::SP);
    const LINK: p::Location = p::Location::Gpr(p::Register::RA);
    const WIDTH: u32 = 4;
    const LOAD_ABSOLUTE_LITERAL: bool = true;

    fn registers() -> Vec<p::Location> {
        use p::Location::*;
        (0..32)
            .map(|i| Gpr(p::Register::new(i).unwrap()))
            .chain([Hi, Lo])
            .collect()
    }
    fn is_call(i: &p::Instruction) -> bool {
        matches!(i, p::Instruction::Jal { .. })
    }
    fn call_register(i: &p::Instruction) -> Option<p::Location> {
        match *i {
            p::Instruction::Jalr {
                rs,
                rd: p::Register::RA,
            } if rs != p::Register::RA => Some(p::Location::Gpr(rs)),
            _ => None,
        }
    }
    fn is_return(i: &p::Instruction) -> bool {
        matches!(
            i,
            p::Instruction::Jr {
                rs: p::Register::RA
            }
        )
    }

    fn frame(i: &p::Instruction) -> Option<Action<p::Location>> {
        use p::{Instruction::*, Location::Gpr, Register as R};
        Some(match *i {
            Addiu {
                rt: R::SP,
                rs: R::SP,
                immediate,
            } => Adjust(i32::from(immediate)),
            Sw {
                rt, base: R::SP, ..
            } => Word(Gpr(rt)),
            Lw {
                rt, base: R::SP, ..
            } if rt != R::SP => Word(Gpr(rt)),
            Lbu {
                rt, base: R::SP, ..
            }
            | Lb {
                rt, base: R::SP, ..
            }
            | Lhu {
                rt, base: R::SP, ..
            }
            | Lh {
                rt, base: R::SP, ..
            } if rt != R::SP => Part,
            Sb { base: R::SP, .. } | Sh { base: R::SP, .. } => Part,
            _ => return None,
        })
    }

    fn memory(l: &p::Location, values: &RegisterValues<p::Location>) -> Option<Address> {
        let p::Location::Memory(m) = l else {
            return None;
        };
        let base = p::Location::Gpr(m.base);
        Some(if base == Self::SP && m.merge.is_none() {
            Stack {
                displacement: i32::from(m.displacement),
                width: m.byte_len,
            }
        } else if values.get(&base).offset_from(&Self::SP).is_some() {
            Alias
        } else {
            Other
        })
    }

    fn span(l: &p::Location, values: &RegisterValues<p::Location>) -> Option<ByteSpan> {
        let p::Location::Memory(m) = l else {
            return None;
        };
        let base = values.get(&p::Location::Gpr(m.base));
        let offset = i32::from(m.displacement);
        // A merge touches only the aligned word containing its effective
        // address. The overlap check already rounds down to word indices.
        span(base, offset, if m.merge.is_some() { 1 } else { m.byte_len })
    }

    fn store_bytes(l: &p::Location, span: Option<ByteSpan>) -> Option<ByteSpan> {
        let p::Location::Memory(m) = l else {
            return None;
        };
        match m.merge {
            Some(side) => Some(merge_bytes(span?, side == p::MergeSide::Left)),
            None => span,
        }
    }

    fn field_address(
        i: &p::Instruction,
        operand: p::Location,
        memory: &p::Location,
        values: &RegisterValues<p::Location>,
    ) -> Option<RegisterValue<p::Location>> {
        if Some(operand) != Self::word_operand(i) {
            return None;
        }
        let p::Location::Memory(m) = memory else {
            return None;
        };
        Some(
            values
                .get(&p::Location::Gpr(m.base))
                .add_signed(i32::from(m.displacement)),
        )
    }

    #[cfg(feature = "field-routines")]
    fn field_delta(i: &p::Instruction, operand: p::Location) -> Option<i32> {
        match *i {
            p::Instruction::Addiu { rt, rs, immediate }
                if rt == rs && operand == p::Location::Gpr(rt) =>
            {
                Some(i32::from(immediate))
            }
            _ if *i == p::Instruction::nop() => Some(0),
            _ => None,
        }
    }

    fn word_operand(i: &p::Instruction) -> Option<p::Location> {
        match *i {
            p::Instruction::Lw { rt, .. } | p::Instruction::Sw { rt, .. } => {
                Some(p::Location::Gpr(rt))
            }
            _ => None,
        }
    }

    fn tests_zero(_: &p::Instruction, _: p::Location) -> bool {
        false
    }

    fn branches_on_zero(i: &p::Instruction, r: p::Location, _: bool) -> bool {
        use p::{Location::Gpr, Register as R};
        matches!(*i, p::Instruction::Beq { rs, rt, .. }
            if (rs == R::ZERO && r == Gpr(rt)) || (rt == R::ZERO && r == Gpr(rs)))
    }

    fn comparison(
        i: &p::Instruction,
        values: Option<&RegisterValues<p::Location>>,
    ) -> Option<Comparison<p::Location>> {
        use p::{Instruction::*, Location::Gpr, Register as R};
        match *i {
            Sltu { rd, rs, rt } if rd != rs && rs != R::ZERO && rd != R::ZERO => {
                let limit = values?.get(&Gpr(rt)).constant()?;
                (limit > 0).then_some(Comparison {
                    source: Gpr(rs),
                    flag: Gpr(rd),
                    limit,
                    signed: false,
                })
            }
            Slti { rs, rt, immediate } | Sltiu { rs, rt, immediate }
                if rs != rt && rs != R::ZERO && rt != R::ZERO && immediate > 0 =>
            {
                Some(Comparison {
                    source: Gpr(rs),
                    flag: Gpr(rt),
                    limit: immediate as u32,
                    signed: matches!(i, Slti { .. }),
                })
            }
            _ => None,
        }
    }
    fn branches_on_set(i: &p::Instruction, r: p::Location) -> bool {
        use p::{Location::Gpr, Register as R};
        matches!(*i, p::Instruction::Bne { rs, rt, .. }
            if (rs == R::ZERO && r == Gpr(rt)) || (rt == R::ZERO && r == Gpr(rs)))
    }

    fn unsigned_load(i: &p::Instruction) -> Option<(p::Location, u32)> {
        let (rt, max) = match *i {
            p::Instruction::Lbu { rt, .. } => (rt, u32::from(u8::MAX)),
            p::Instruction::Lhu { rt, .. } => (rt, u32::from(u16::MAX)),
            _ => return None,
        };
        (rt != p::Register::ZERO).then_some((p::Location::Gpr(rt), max))
    }
}

#[cfg(feature = "sh2-core")]
impl Machine for h::Sh2 {
    fn point(pc: u32) -> u32 {
        pc
    }
    fn jump_register(i: &h::Instruction) -> Option<h::Location> {
        match *i {
            h::Instruction::Jmp { rm } => Some(h::Location::Register(rm)),
            _ => None,
        }
    }
    const SP: h::Location = h::Location::Register(h::Register::R15);
    const LINK: h::Location = h::Location::Pr;
    #[cfg(feature = "field-routines")]
    const TEST_FLAG: Option<h::Location> = Some(h::Location::SrField(h::SrField::T));
    #[cfg(feature = "field-routines")]
    super::routes::superh!(sh2, h::Location::Register);
    const WIDTH: u32 = 2;
    const LOAD_ABSOLUTE_LITERAL: bool = false;

    fn registers() -> Vec<h::Location> {
        use h::Location::*;
        (0..16)
            .map(|i| Register(h::Register::new(i).unwrap()))
            .chain([Pr, Sr, Gbr, Vbr, Mach, Macl])
            .collect()
    }
    fn is_call(i: &h::Instruction) -> bool {
        matches!(i, h::Instruction::Bsr { .. })
    }
    fn call_register(i: &h::Instruction) -> Option<h::Location> {
        match *i {
            h::Instruction::Jsr { rm } => Some(h::Location::Register(rm)),
            _ => None,
        }
    }
    fn is_return(i: &h::Instruction) -> bool {
        matches!(i, h::Instruction::Rts)
    }
    fn frame(i: &h::Instruction) -> Option<Action<h::Location>> {
        use h::{Instruction::*, Location::*, Register as R};
        Some(match *i {
            AddImm { rn: R::R15, imm } => Adjust(i32::from(imm)),
            MovReg { rm, rn: R::R15 } => Restore(Register(rm)),
            MovLStore { rm, .. } | MovLDispStore { rm, .. } => Word(Register(rm)),
            MovLLoad { rn, .. } | MovLDispLoad { rn, .. } if rn != R::R15 => Word(Register(rn)),
            MovLStorePreDec { rm, rn: R::R15 } if rm != R::R15 => Push(Register(rm)),
            MovLLoadPostInc { rm: R::R15, rn } if rn != R::R15 => Pop(Register(rn)),
            StsLPr { rn: R::R15 } => Push(Pr),
            LdsLPr { rm: R::R15 } => Pop(Pr),
            StcLSr { rn: R::R15 } => Push(Sr),
            LdcLSr { rm: R::R15 } => Pop(Sr),
            _ => return None,
        })
    }
    fn status(l: h::Location) -> bool {
        l == h::Location::Sr
    }
    fn span(l: &h::Location, values: &RegisterValues<h::Location>) -> Option<ByteSpan> {
        let h::Location::Memory(m) = l else {
            return None;
        };
        superh_span(crate::superh::sh2(*m)?, values, m.byte_len)
    }

    fn field_address(
        i: &h::Instruction,
        operand: h::Location,
        memory: &h::Location,
        values: &RegisterValues<h::Location>,
    ) -> Option<RegisterValue<h::Location>> {
        use h::Instruction::*;
        let (MovLLoad { rn, .. }
        | MovLDispLoad { rn, .. }
        | MovLR0LoadIndexed { rn, .. }
        | MovLStore { rm: rn, .. }
        | MovLDispStore { rm: rn, .. }
        | MovLR0StoreIndexed { rm: rn, .. }) = *i
        else {
            return None;
        };
        let h::Location::Memory(m) = memory else {
            return None;
        };
        if operand != h::Location::Register(rn) {
            return None;
        }
        super::fields::address(crate::superh::sh2(*m)?, values)
    }

    #[cfg(feature = "field-routines")]
    fn field_delta(i: &h::Instruction, operand: h::Location) -> Option<i32> {
        match *i {
            h::Instruction::AddImm { rn, imm } if operand == h::Location::Register(rn) => {
                Some(i32::from(imm))
            }
            h::Instruction::Nop => Some(0),
            _ => None,
        }
    }

    fn word_operand(i: &h::Instruction) -> Option<h::Location> {
        match *i {
            h::Instruction::MovLLoad { rn: r, .. } | h::Instruction::MovLStore { rm: r, .. } => {
                Some(h::Location::Register(r))
            }
            _ => None,
        }
    }

    fn tests_zero(i: &h::Instruction, r: h::Location) -> bool {
        matches!(*i, h::Instruction::Tst { rm, rn } if rm == rn && r == h::Location::Register(rm))
    }

    fn branches_on_zero(i: &h::Instruction, _: h::Location, tested: bool) -> bool {
        tested && matches!(i, h::Instruction::Bt { .. } | h::Instruction::Bts { .. })
    }
    fn memory(l: &h::Location, values: &RegisterValues<h::Location>) -> Option<Address> {
        use h::{Addressing::*, Location as L, Register as R};
        let L::Memory(m) = l else { return None };
        let alias = |r| values.get(&L::Register(r)).offset_from(&Self::SP).is_some();
        let stack = |r, d| superh_stack(values, Self::SP, L::Register(r), d, m.byte_len);
        Some(match m.addressing {
            PreDecrement(R::R15) | PostIncrement(R::R15) => Stack {
                displacement: 0,
                width: m.byte_len,
            },
            Register(r) => stack(r, 0),
            Displacement { base, displacement } => stack(base, displacement),
            PreDecrement(r) | PostIncrement(r) if alias(r) => Alias,
            IndexedR0(r) if alias(r) || alias(R::R0) => Alias,
            GbrIndexedR0 if alias(R::R0) => Alias,
            ExceptionFrame | ExceptionReturnFrame => Alias,
            _ => Other,
        })
    }
}

#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
pub(super) fn superh_stack<L: Clone + Eq>(
    values: &RegisterValues<L>,
    sp: L,
    base: L,
    bytes: u16,
    width: u8,
) -> Address {
    // Both register offsets are relative to the entry SP. The operand
    // already carries a byte displacement. Frame checks use the live SP.
    let Some(origin) = values.get(&base).offset_from(&sp) else {
        return Address::Other;
    };
    let Some(current) = values.get(&sp).offset_from(&sp) else {
        return Address::Alias;
    };
    let at = i64::from(origin) + i64::from(bytes) - i64::from(current);
    match i32::try_from(at) {
        Ok(displacement) => Address::Stack {
            displacement,
            width,
        },
        Err(_) => Address::Alias,
    }
}

#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
pub(super) fn superh_span<L: Clone + Eq>(
    address: crate::superh::Address<L>,
    values: &RegisterValues<L>,
    width: u8,
) -> Option<ByteSpan> {
    use crate::superh::Address::*;
    match address {
        Base(l, d) => span(values.get(&l), d, width),
        Sum(a, b) => indexed_span(values.get(&a), values.get(&b), width),
        Literal(a) => span(RegisterValue::<L>::Constant(a), 0, width),
    }
}

pub(super) fn span<L>(base: RegisterValue<L>, offset: i32, width: u8) -> Option<ByteSpan> {
    indexed_span(base, RegisterValue::Constant(offset as u32), width)
}

// Little-endian SWL selects through the effective byte, SWR from it.
// Both selected endpoints are monotone across all containing words.
#[cfg(any(feature = "psx-r3000a-core", feature = "allegrex-core"))]
pub(super) fn merge_bytes(addresses: ByteSpan, left: bool) -> ByteSpan {
    let first = addresses.first();
    let last = addresses.last();
    let range = if left {
        (first & !3)..=last
    } else {
        first..=(last | 3)
    };
    ByteSpan::indexed(0, range, 1, 1).expect("merge expands an ordered interval")
}

// None means an unresolved pointer. Never turn a known wraparound
// interval into permission to ignore a possible word overlap.
fn indexed_span<L>(base: RegisterValue<L>, index: RegisterValue<L>, width: u8) -> Option<ByteSpan> {
    let a = base.unsigned_range()?;
    let b = index.unsigned_range()?;
    let first = a.start().wrapping_add(*b.start());
    let extent = (a.end() - a.start()).checked_add(b.end() - b.start());
    Some(
        extent
            .and_then(|n| ByteSpan::indexed(first, 0..=n, 1, u32::from(width)))
            .unwrap_or(ByteSpan::ALL),
    )
}

#[cfg(all(kani, any(feature = "psx-r3000a-core", feature = "allegrex-core")))]
#[kani::proof]
fn merge_store_lanes() {
    let first: u32 = kani::any();
    let last: u32 = kani::any();
    let probe: u32 = kani::any();
    let left: bool = kani::any();
    kani::assume(first <= last);
    let addresses = ByteSpan::indexed(0, first..=last, 1, 1).unwrap();
    let bytes = merge_bytes(addresses, left);
    // Enumerate the four possible effective bytes of the probe's word.
    // A transfer in another word can never select this lane.
    let selected = |lane: u32| {
        let address = (probe / 4) * 4 + lane;
        first <= address
            && address <= last
            && if left {
                probe % 4 <= lane
            } else {
                probe % 4 >= lane
            }
    };
    assert_eq!(
        bytes.first() <= probe && probe <= bytes.last(),
        selected(0) || selected(1) || selected(2) || selected(3)
    );
}

#[cfg(kani)]
mod proofs;
