//! Register-only transfer rules. The ISA remains the owner of reads/writes.
//! Sources: IDT R30xx Software Reference Manual, Hitachi SH-1/SH-2 Programming
//! Manual, WDC W65C816S data sheet and NEC V-series User's Manual.
//! Additional sources are listed in the corresponding profile modules.
#[cfg(feature = "allegrex")]
mod allegrex;
#[cfg(feature = "arm7tdmi")]
mod arm;
#[cfg(feature = "m68000")]
pub(crate) mod m68000;
#[cfg(feature = "rp2a03")]
mod rp2a03;
#[cfg(feature = "sh4")]
mod sh4;
#[cfg(feature = "sm83")]
mod sm83;
#[cfg(feature = "z80")]
pub(crate) mod z80;
#[cfg(any(
    feature = "psx-r3000a",
    feature = "sh2",
    feature = "v30",
    feature = "w65c816"
))]
use super::RegisterProfile;
#[cfg(any(
    feature = "allegrex",
    feature = "arm7tdmi",
    feature = "psx-r3000a",
    feature = "sh2",
    feature = "sh4",
    feature = "m68000"
))]
use super::RegisterValue;
#[cfg(any(
    feature = "allegrex",
    feature = "arm7tdmi",
    feature = "psx-r3000a",
    feature = "sh2",
    feature = "sh4",
    feature = "m68000"
))]
use RegisterValue::{Constant, EntryOffset, Unknown, UnsignedRange};
#[cfg(feature = "psx-r3000a")]
use psx_r3000a as p;
#[cfg(feature = "sh2")]
use sh2 as h;
#[cfg(feature = "v30")]
use v30 as v;
#[cfg(feature = "w65c816")]
use w65c816 as w;

// Word arithmetic is modular. For an interval we only keep a bound if
// both endpoints stay in order and in range.
#[cfg(any(
    feature = "allegrex",
    feature = "arm7tdmi",
    feature = "psx-r3000a",
    feature = "sh2",
    feature = "sh4",
    feature = "m68000"
))]
impl<L> RegisterValue<L> {
    pub(crate) fn add_signed(self, delta: i32) -> Self {
        match self {
            Constant(n) => Constant(n.wrapping_add_signed(delta)),
            EntryOffset { base, offset } => offset
                .checked_add(delta)
                .map_or(Unknown, |offset| EntryOffset { base, offset }),
            UnsignedRange { min, max } => {
                match (min.checked_add_signed(delta), max.checked_add_signed(delta)) {
                    (Some(min), Some(max)) => UnsignedRange { min, max },
                    _ => Unknown,
                }
            }
            Unknown => Unknown,
        }
    }

    #[cfg(any(
        feature = "allegrex",
        feature = "arm7tdmi",
        feature = "psx-r3000a",
        feature = "sh2",
        feature = "sh4"
    ))]
    pub(crate) fn plus(self, other: Self) -> Self {
        match (self, other) {
            (UnsignedRange { min, max }, Constant(n))
            | (Constant(n), UnsignedRange { min, max }) => {
                // An unsigned base may be in the upper half of memory.
                // Check the last address before adding it to either bound.
                match max.checked_add(n) {
                    Some(max) => UnsignedRange { min: min + n, max },
                    None => Unknown,
                }
            }
            (value, Constant(n)) | (Constant(n), value) => value.add_signed(n as i32),
            _ => Unknown,
        }
    }

    #[cfg(any(
        feature = "allegrex",
        feature = "psx-r3000a",
        feature = "sh2",
        feature = "sh4"
    ))]
    fn masked(self, mask: u32) -> Self {
        match self {
            Constant(n) => Constant(n & mask),
            _ if mask == 0 => Constant(0),
            _ => UnsignedRange { min: 0, max: mask },
        }
    }

    #[cfg(any(
        feature = "allegrex",
        feature = "arm7tdmi",
        feature = "psx-r3000a",
        feature = "sh4"
    ))]
    fn left(self, shift: u8) -> Self {
        if shift == 0 {
            return self;
        }
        let Some(factor) = 1u32.checked_shl(u32::from(shift)) else {
            return Unknown;
        };
        match self {
            Constant(n) => Constant(n.wrapping_mul(factor)),
            UnsignedRange { min, max } if max.checked_mul(factor).is_some() => UnsignedRange {
                min: min * factor,
                max: max * factor,
            },
            _ => Unknown,
        }
    }

    #[cfg(any(
        feature = "allegrex",
        feature = "arm7tdmi",
        feature = "psx-r3000a",
        feature = "sh4"
    ))]
    fn right(self, shift: u8) -> Self {
        match (self, shift) {
            (value, 0) => value,
            (_, 32..) => Unknown,
            (Constant(n), _) => Constant(n >> shift),
            (UnsignedRange { min, max }, _) => UnsignedRange {
                min: min >> shift,
                max: max >> shift,
            },
            _ => UnsignedRange {
                min: 0,
                max: u32::MAX >> shift,
            },
        }
    }
}

/// Identify a pending integer GPR after a normally completing PSX load or
/// coprocessor read. This excludes coprocessor-internal latency and GPR zero.
/// See the CPU Specifications "Caution - Load Delay" sections at
/// <https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/>.
///
/// # Register definitions across a delay slot
///
/// A PSX load in a branch slot leaves the old value visible to the first
/// instruction at the destination. The subsequent read sees the new definition.
///
/// ```
/// use program_analysis::{Definition, RegisterAnalysis};
/// use psx_r3000a::{Instruction as I, Location::Gpr, PsxR3000A, Register as R};
///
/// let code = [
///     (0, I::Addiu { rt: R::T0, rs: R::ZERO, immediate: 9 }),
///     (4, I::J { target: 32 }),
///     (8, I::Lw { rt: R::T0, base: R::A0, offset: 0 }),
///     (32, I::Addiu { rt: R::T1, rs: R::T0, immediate: 1 }),
///     (36, I::Addu { rd: R::T2, rs: R::T0, rt: R::ZERO }),
/// ];
/// let t0 = Gpr(R::T0);
/// let t1 = Gpr(R::T1);
/// let analysis = RegisterAnalysis::<PsxR3000A>::analyze(&code, 0, &[t0, t1]).unwrap();
/// assert_eq!(analysis.graph().slot_owner(2), Some(1));
/// assert_eq!(analysis.before(4, &t1).unwrap().constant, Some(10));
/// assert_eq!(analysis.before(4, &t0).unwrap().constant, None);
/// assert_eq!(analysis.uses(Definition::Write(2), &t0), Some(vec![4]));
/// ```
#[cfg(feature = "psx-r3000a")]
pub fn pending_load(i: &p::Instruction) -> Option<p::Register> {
    use p::Instruction::*;
    let r = match *i {
        Lb { rt, .. }
        | Lbu { rt, .. }
        | Lh { rt, .. }
        | Lhu { rt, .. }
        | Lw { rt, .. }
        | Lwl { rt, .. }
        | Lwr { rt, .. }
        | Mfc0 { rt, .. }
        | Mfc2 { rt, .. }
        | Cfc2 { rt, .. } => rt,
        _ => return None,
    };
    (r != p::Register::ZERO).then_some(r)
}

#[cfg(feature = "psx-r3000a")]
impl RegisterProfile for p::PsxR3000A {
    fn tracks(l: &p::Location) -> bool {
        matches!(l, p::Location::Gpr(_) | p::Location::Hi | p::Location::Lo)
    }
    fn initial(l: &p::Location) -> Option<u32> {
        (*l == p::Location::Gpr(p::Register::ZERO)).then_some(0)
    }
    fn slot(i: &p::Instruction, _: &u32) -> bool {
        !i.has_delay_slot()
    }
    fn delayed(i: &p::Instruction) -> Option<p::Location> {
        pending_load(i).map(p::Location::Gpr)
    }
    fn forwards(first: &p::Instruction, second: &p::Instruction) -> bool {
        // IDT R30xx Software Reference Manual, p.113 and Appendix A,
        // LWL/LWR. Only the late merge input bypasses the load delay.
        use p::Instruction::{Lwl, Lwr};
        matches!((first, second),
            (Lwl { rt: dest, .. }, Lwr { rt, base, .. }) |
            (Lwr { rt: dest, .. }, Lwl { rt, base, .. })
            if dest == rt && rt != base && *rt != p::Register::ZERO)
    }
    fn constant(
        i: &p::Instruction,
        pc: &u32,
        l: &p::Location,
        read: impl Fn(&p::Location) -> Option<u32>,
    ) -> Option<u32> {
        Self::value(i, pc, l, |l| read(l).into()).constant()
    }
    fn entry_base(l: &p::Location) -> bool {
        matches!(l, p::Location::Gpr(r) if *r != p::Register::ZERO)
    }
    fn value(
        i: &p::Instruction,
        pc: &u32,
        location: &p::Location,
        read: impl Fn(&p::Location) -> RegisterValue<p::Location>,
    ) -> RegisterValue<p::Location> {
        use p::{
            Instruction::*,
            Location::{Gpr, Lo},
            Register as R,
        };
        let reg = |r| {
            if r == R::ZERO {
                Constant(0)
            } else {
                read(&Gpr(r))
            }
        };
        let binary = |rs, rt, f: fn(u32, u32) -> u32| {
            reg(rs)
                .constant()
                .zip(reg(rt).constant())
                .map(|(s, t)| f(s, t))
                .into()
        };
        match *i {
            Lui { immediate, .. } => Constant(u32::from(immediate) << 16),
            Ori {
                rs, immediate: 0, ..
            } => reg(rs),
            Ori { rs, immediate, .. } => {
                reg(rs).constant().map(|n| n | u32::from(immediate)).into()
            }
            Andi { rs, immediate, .. } => reg(rs).masked(u32::from(immediate)),
            Addiu { rs, immediate, .. } => reg(rs).add_signed(i32::from(immediate)),
            Addu { rs, rt, .. } => reg(rs).plus(reg(rt)),
            Subu { rs, rt, .. } => binary(rs, rt, u32::wrapping_sub),
            Sltu { rs, rt, .. } | Slt { rs, rt, .. } => {
                let compare = if matches!(i, Sltu { .. }) {
                    |s, t| u32::from(s < t)
                } else {
                    |s, t| u32::from((s as i32) < (t as i32))
                };
                match binary(rs, rt, compare) {
                    Unknown => UnsignedRange { min: 0, max: 1 },
                    exact => exact,
                }
            }
            Slti { rs, immediate, .. } | Sltiu { rs, immediate, .. } => match reg(rs).constant() {
                Some(n) if matches!(i, Sltiu { .. }) => {
                    Constant(u32::from(n < i32::from(immediate) as u32))
                }
                Some(n) => Constant(u32::from((n as i32) < i32::from(immediate))),
                None => UnsignedRange { min: 0, max: 1 },
            },
            // Signed and unsigned products have the same low word.
            Mult { rs, rt } | Multu { rs, rt } if *location == Lo => {
                binary(rs, rt, u32::wrapping_mul)
            }
            Mflo { .. } => read(&Lo),
            Sll { rt, shift, .. } => reg(rt).left(shift),
            Srl { rt, shift, .. } => reg(rt).right(shift),
            Jal { .. } | Jalr { .. } | Bltzal { .. } | Bgezal { .. } => {
                Constant(pc.wrapping_add(8))
            }
            _ => Unknown,
        }
    }
}

#[cfg(feature = "sh2")]
impl RegisterProfile for h::Sh2 {
    const RETAIN_INSTRUCTIONS: bool = true;
    fn literal(
        i: &h::Instruction,
        pc: &u32,
        _: &typed_isa_core::ProfileSemantics<Self>,
        pool: &std::collections::BTreeMap<u32, [u8; 4]>,
    ) -> Option<(h::Location, u32)> {
        if let h::Instruction::MovLPcRel { rn, .. } = *i {
            let word = pool.get(&i.literal_pool_address(*pc)?)?;
            Some((h::Location::Register(rn), u32::from_be_bytes(*word)))
        } else {
            None
        }
    }
    fn tracks(l: &h::Location) -> bool {
        !matches!(l, h::Location::Memory(_))
    }
    fn slot(i: &h::Instruction, pc: &u32) -> bool {
        // A PC-relative operand in a slot uses the transfer's destination.
        !i.is_illegal_delay_slot() && i.literal_pool_address(*pc).is_none()
    }
    fn constant(
        i: &h::Instruction,
        pc: &u32,
        l: &h::Location,
        read: impl Fn(&h::Location) -> Option<u32>,
    ) -> Option<u32> {
        Self::value(i, pc, l, |l| read(l).into()).constant()
    }
    fn entry_base(l: &h::Location) -> bool {
        matches!(l, h::Location::Register(_))
    }
    fn accepts_input(_: &u32, l: &h::Location, _: u32) -> bool {
        Self::entry_base(l) || matches!(l, h::Location::Gbr | h::Location::Vbr)
    }
    fn value(
        i: &h::Instruction,
        pc: &u32,
        dest: &h::Location,
        read: impl Fn(&h::Location) -> RegisterValue<h::Location>,
    ) -> RegisterValue<h::Location> {
        use h::{Instruction::*, Location::*};
        match *i {
            MovImm { imm, .. } => Constant(i32::from(imm) as u32),
            MovReg { rm, .. } | LdsPr { rm } => read(&Register(rm)),
            StsPr { .. } => read(&Pr),
            LdcGbr { rm } | LdcVbr { rm } => read(&Register(rm)),
            StcGbr { .. } => read(&Gbr),
            StcVbr { .. } => read(&Vbr),
            AddImm { rn, imm } => read(&Register(rn)).add_signed(i32::from(imm)),
            Add { rn, rm } => read(&Register(rn)).plus(read(&Register(rm))),
            ExtuB { rm, .. } => read(&Register(rm)).masked(0xff),
            ExtuW { rm, .. } => read(&Register(rm)).masked(0xffff),
            AndImm { imm } => read(&Register(h::Register::R0)).masked(u32::from(imm)),
            Mova { .. } => i.literal_pool_address(*pc).into(),
            Bsr { .. } | Bsrf { .. } | Jsr { .. } => Constant(pc.wrapping_add(4)),
            _ => match *dest {
                Register(r) => crate::superh::sh2_update(i, pc, r)
                    .map_or(Unknown, |delta| read(dest).add_signed(delta)),
                _ => Unknown,
            },
        }
    }
}

#[cfg(feature = "v30")]
impl RegisterProfile for v::V30 {
    fn tracks(l: &v::Location) -> bool {
        use v::Location::*;
        matches!(
            l,
            Register16(_) | Register8(_) | SegmentRegister(_) | Flags | Flag(_)
        )
    }
    fn constant(
        i: &v::Instruction,
        _: &v::AnalysisPoint,
        l: &v::Location,
        read: impl Fn(&v::Location) -> Option<u32>,
    ) -> Option<u32> {
        use v::{Instruction::Mov, Location::*, Operand::*};
        match (i, l) {
            (
                Mov {
                    dest: Reg16(_),
                    src: Imm16(n),
                },
                Register16(_),
            ) => Some(u32::from(*n)),
            (
                Mov {
                    dest: Reg8(_),
                    src: Imm8(n),
                },
                Register8(_),
            ) => Some(u32::from(*n)),
            (
                Mov {
                    dest: Reg16(_),
                    src: Reg16(r),
                },
                Register16(_),
            ) => read(&Register16(*r)),
            (
                Mov {
                    dest: Reg8(_),
                    src: Reg8(r),
                },
                Register8(_),
            ) => read(&Register8(*r)),
            _ => None,
        }
    }
}

// WDC §§2.7 and 7.20. In M8 the hidden B byte still supplies a wide
// index or a transfer from C. In X8 the upper index bytes are zero.
#[cfg(feature = "w65c816")]
fn w65_transfer(
    op: w::Mnemonic,
    mode: w::CpuMode,
    location: &w::Location,
    read: impl Fn(&w::Location) -> Option<u32>,
) -> Option<u32> {
    use w::{
        AccumulatorView::{Full, High, Low},
        Location::Register,
        Mnemonic::*,
        RegisterLocation::*,
        Width::{Eight, Sixteen},
    };
    let widths = mode.widths();
    let mask = |width| if width == Eight { 0xff } else { 0xffff };
    let acc = |width| {
        if let Some(c) = read(&Register(Accumulator(Full))) {
            return Some(c & mask(width));
        }
        let a = read(&Register(Accumulator(Low)))? & 0xff;
        Some(if width == Eight {
            a
        } else {
            let b = read(&Register(Accumulator(High)))? & 0xff;
            (b << 8) | a
        })
    };
    let index = |reg: fn(w::Width) -> w::RegisterLocation, dest| {
        let src = if dest == Eight { Eight } else { widths.index };
        let n = read(&Register(reg(src))).or_else(|| read(&Register(reg(widths.index))))?;
        Some(n & mask(src))
    };
    let stack = |n| {
        if mode == w::CpuMode::Emulation {
            0x100 | (n & 0xff)
        } else {
            n & 0xffff
        }
    };
    match (op, location) {
        (Xba, Register(Accumulator(High))) => acc(Eight),
        (Xba, Register(Accumulator(Low))) => read(&Register(Accumulator(High)))
            .or_else(|| read(&Register(Accumulator(Full))).map(|n| n >> 8))
            .map(|n| n & 0xff),
        (Tax, Register(X(w))) | (Tay, Register(Y(w))) => acc(*w),
        (Txa, Register(Accumulator(_))) => index(X, widths.accumulator),
        (Tya, Register(Accumulator(_))) => index(Y, widths.accumulator),
        (Txy, Register(Y(w))) => index(X, *w),
        (Tyx, Register(X(w))) => index(Y, *w),
        (Tsx, Register(X(w))) => Some(read(&Register(StackPointer))? & mask(*w)),
        (Txs, Register(StackPointer)) => Some(stack(index(X, widths.index)?)),
        (Tcs, Register(StackPointer)) => Some(stack(acc(if mode == w::CpuMode::Emulation {
            Eight
        } else {
            Sixteen
        })?)),
        (Tsc, Register(Accumulator(Full))) => Some(stack(read(&Register(StackPointer))?)),
        (Tcd, Register(DirectPage)) => acc(Sixteen),
        (Tdc, Register(Accumulator(Full))) => Some(read(&Register(DirectPage))? & 0xffff),
        _ => None,
    }
}

#[cfg(feature = "w65c816")]
fn w65_input(at: &w::AnalysisPoint, l: &w::Location, n: u32) -> bool {
    use w::{Location::Register, RegisterLocation::*, Width::Eight};
    let Some(mode) = at.mode() else { return false };
    match l {
        Register(DataBank) => n <= 0xff,
        Register(DirectPage) => n <= 0xffff,
        Register(StackPointer) if mode == w::CpuMode::Emulation => (0x100..=0x1ff).contains(&n),
        Register(StackPointer) => n <= 0xffff,
        Register(X(width) | Y(width)) if *width == mode.widths().index => {
            n <= if *width == Eight { 0xff } else { 0xffff }
        }
        _ => false,
    }
}

// Use the frame width already established by the profile. Emulation
// constrains the final S even on instructions whose transfer can cross
// the stack page midway through the operation (WDC §7.1).
#[cfg(feature = "w65c816")]
fn w65_stack_after(i: &w::Instruction, at: &w::AnalysisPoint, s: u32) -> Option<u32> {
    let mode = at.mode()?;
    let facts = w::semantics_at(i, at.location(), mode).ok()?;
    facts.location_accesses.iter().find_map(|access| {
        let w::Location::Memory(memory) = &access.location else {
            return None;
        };
        if memory.address() != &w::MemoryAddress::Stack {
            return None;
        }
        let width = u32::from(memory.byte_len());
        let after = match access.kind {
            typed_isa_core::AccessKind::Read => s.wrapping_add(width),
            typed_isa_core::AccessKind::Write => s.wrapping_sub(width),
        };
        Some(if mode == w::CpuMode::Emulation {
            0x100 | (after & 0xff)
        } else {
            after & 0xffff
        })
    })
}

#[cfg(feature = "w65c816")]
macro_rules! native {
    ($cpu:ty) => {
        impl RegisterProfile for $cpu {
            const RETAIN_INSTRUCTIONS: bool = true;

            fn tracks(l: &w::Location) -> bool {
                !matches!(l, w::Location::Memory(_))
            }
            fn accepts_input(at: &w::AnalysisPoint, l: &w::Location, n: u32) -> bool {
                w65_input(at, l, n)
            }
            fn constant(
                i: &w::Instruction,
                at: &w::AnalysisPoint,
                l: &w::Location,
                read: impl Fn(&w::Location) -> Option<u32>,
            ) -> Option<u32> {
                use w::{
                    AddressingMode::Immediate, Location::Register, Mnemonic::*, Operand,
                    RegisterLocation::*, Width::Eight,
                };
                match (i.mnemonic, i.mode, l) {
                    (Lda | Ldx | Ldy, Immediate, Register(Accumulator(_) | X(_) | Y(_))) => {
                        match i.operand {
                            Operand::Byte(n) => Some(u32::from(n)),
                            Operand::Word(n) => Some(u32::from(n)),
                            _ => None,
                        }
                    }
                    (Inx | Iny | Dex | Dey, _, Register(X(width) | Y(width))) => {
                        let mask = if *width == Eight { 0xff } else { 0xffff };
                        let step = if matches!(i.mnemonic, Inx | Iny) {
                            1
                        } else {
                            -1
                        };
                        Some(read(l)?.wrapping_add_signed(step) & mask)
                    }
                    (Mvn | Mvp, _, Register(DataBank)) => match i.operand {
                        Operand::BlockMove {
                            destination_bank, ..
                        } => Some(u32::from(destination_bank)),
                        _ => None,
                    },
                    (op, _, Register(StackPointer)) if !matches!(op, Tcs | Txs) => {
                        w65_stack_after(i, at, read(l)?)
                    }
                    _ => w65_transfer(i.mnemonic, at.mode()?, l, read),
                }
            }
        }
    };
}
#[cfg(feature = "w65c816")]
native!(w::W65C816M8X8);
#[cfg(feature = "w65c816")]
native!(w::W65C816M8X16);
#[cfg(feature = "w65c816")]
native!(w::W65C816M16X8);
#[cfg(feature = "w65c816")]
native!(w::W65C816M16X16);
