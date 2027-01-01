//! Register-only transfer rules. The ISA remains the owner of reads/writes.
//! Sources: IDT R30xx Software Reference Manual, Hitachi SH-1/SH-2 Programming
//! Manual, WDC W65C816S data sheet and NEC V-series User's Manual.
//! Additional sources are listed in the corresponding profile modules.

// All workspace profiles implement InlineEncode. Keep that extra bound
// local to their implementations so owned-only downstream profiles work.
#[allow(unused_macros)] // No profile is built with all CPU features off.
macro_rules! inline_encoding {
    () => {
        fn with_instruction_bytes<R>(
            instruction: &Self::Instruction,
            at: &Self::CodeLocation,
            inspect: impl FnOnce(&[u8]) -> R,
        ) -> Result<R, Self::EncodeError> {
            <Self as typed_isa_core::InlineEncode>::with_encoded(instruction, at, inspect)
        }
    };
}

#[cfg(feature = "allegrex-core")]
mod allegrex;
#[cfg(feature = "arm7tdmi")]
pub(crate) mod arm;
#[cfg(any(
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "huc6280",
    feature = "rp2a03",
    feature = "w65c816"
))]
pub(crate) mod compare_flags;
#[cfg(feature = "huc6280")]
mod huc6280;
#[cfg(feature = "m68000-core")]
pub(crate) mod m68000;
#[cfg(feature = "rp2a03")]
mod rp2a03;
#[cfg(feature = "sh4-core")]
mod sh4;
#[cfg(feature = "sm83-core")]
pub(crate) mod sm83;
#[cfg(feature = "z80-core")]
pub(crate) mod z80;
#[cfg(any(
    feature = "psx-r3000a-core",
    feature = "sh2-core",
    feature = "v30",
    feature = "w65c816"
))]
use super::RegisterProfile;
#[cfg(any(
    feature = "v810",
    feature = "allegrex-core",
    feature = "arm7tdmi",
    feature = "powerpc-gekko-750cl",
    feature = "psx-r3000a-core",
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "m68000-core"
))]
use super::RegisterValue;
#[cfg(any(
    feature = "v810",
    feature = "allegrex-core",
    feature = "arm7tdmi",
    feature = "powerpc-gekko-750cl",
    feature = "psx-r3000a-core",
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "m68000-core"
))]
use RegisterValue::{Constant, EntryOffset, Unknown, UnsignedRange};
#[cfg(feature = "psx-r3000a-core")]
use psx_r3000a as p;
#[cfg(feature = "sh2-core")]
use sh2 as h;
#[cfg(feature = "i386")]
pub(crate) mod i386;
#[cfg(feature = "powerpc-gekko-750cl")]
pub(crate) mod powerpc;
#[cfg(feature = "r5900")]
pub(crate) mod r5900;
#[cfg(feature = "tlcs900h")]
pub(crate) mod tlcs900h;
#[cfg(feature = "v30")]
pub(crate) mod v30;
#[cfg(feature = "v810")]
pub(crate) mod v810;
#[cfg(feature = "vr4300")]
pub(crate) mod vr4300;
#[cfg(feature = "w65c816")]
mod w65c816;

// Word arithmetic is modular. For an interval we only keep a bound if
// both endpoints stay in order and in range.
#[cfg(any(
    feature = "v810",
    feature = "allegrex-core",
    feature = "arm7tdmi",
    feature = "powerpc-gekko-750cl",
    feature = "psx-r3000a-core",
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "m68000-core"
))]
impl<L> RegisterValue<L> {
    #[cfg(any(feature = "allegrex-core", feature = "sh2-core", feature = "sh4-core"))]
    fn signed_byte(self) -> Self {
        self.constant().map(|x| x as i8 as i32 as u32).into()
    }

    #[cfg(any(feature = "allegrex-core", feature = "sh2-core", feature = "sh4-core"))]
    fn signed_halfword(self) -> Self {
        self.constant().map(|x| x as i16 as i32 as u32).into()
    }

    #[cfg(any(
        feature = "psx-r3000a-core",
        feature = "allegrex-core",
        feature = "arm7tdmi",
        feature = "v810"
    ))]
    fn arithmetic_right(self, amount: u8) -> Self {
        if amount == 0 {
            return self;
        }
        self.constant()
            .map(|n| ((n as i32) >> amount.min(31)) as u32)
            .into()
    }

    #[cfg(any(feature = "allegrex-core", feature = "arm7tdmi"))]
    fn rotate_right(self, amount: u8) -> Self {
        if amount & 31 == 0 {
            return self;
        }
        self.constant()
            .map(|n| n.rotate_right(amount.into()))
            .into()
    }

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
        feature = "v810",
        feature = "allegrex-core",
        feature = "arm7tdmi",
        feature = "powerpc-gekko-750cl",
        feature = "psx-r3000a-core",
        feature = "sh2-core",
        feature = "sh4-core"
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
        feature = "v810",
        feature = "allegrex-core",
        feature = "arm7tdmi",
        feature = "psx-r3000a-core",
        feature = "sh2-core",
        feature = "sh4-core"
    ))]
    fn and(self, rhs: Self) -> Self {
        match (self, rhs) {
            (value, Constant(n)) | (Constant(n), value) => value.masked(n),
            _ => Unknown,
        }
    }

    #[cfg(any(
        feature = "v810",
        feature = "allegrex-core",
        feature = "arm7tdmi",
        feature = "psx-r3000a-core",
        feature = "sh2-core",
        feature = "sh4-core"
    ))]
    fn masked(self, mask: u32) -> Self {
        match self {
            Constant(n) => Constant(n & mask),
            _ if mask == 0 => Constant(0),
            _ => UnsignedRange { min: 0, max: mask },
        }
    }

    #[cfg(any(
        feature = "v810",
        feature = "allegrex-core",
        feature = "arm7tdmi",
        feature = "psx-r3000a-core",
        feature = "sh2-core",
        feature = "sh4-core"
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
        feature = "v810",
        feature = "allegrex-core",
        feature = "arm7tdmi",
        feature = "psx-r3000a-core",
        feature = "sh2-core",
        feature = "sh4-core"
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

#[cfg(any(
    feature = "psx-r3000a-core",
    feature = "allegrex-core",
    feature = "v810"
))]
fn word_product(x: u32, y: u32, signed: bool) -> u64 {
    if signed {
        (i64::from(x as i32) * i64::from(y as i32)) as u64
    } else {
        u64::from(x) * u64::from(y)
    }
}

// PSX-SPX, CPU specifications, Multiply/divide. The PSX defines both
// words even for division by zero and signed MIN / -1. Return (HI, LO).
#[cfg(feature = "psx-r3000a-core")]
fn psx_divide(x: u32, y: u32, signed: bool) -> (u32, u32) {
    if y == 0 {
        (
            x,
            if signed && (x as i32) < 0 {
                1
            } else {
                u32::MAX
            },
        )
    } else if signed {
        let (x, y) = (x as i32, y as i32);
        (x.wrapping_rem(y) as u32, x.wrapping_div(y) as u32)
    } else {
        (x % y, x / y)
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
#[cfg(feature = "psx-r3000a-core")]
pub fn pending_load(i: &p::Instruction) -> Option<p::Register> {
    use p::Instruction::*;
    // PSX-SPX, COP0 r16-r31. MFC0 from an absent selector leaves rt untouched.
    let r = match *i {
        Lb { rt, .. }
        | Lbu { rt, .. }
        | Lh { rt, .. }
        | Lhu { rt, .. }
        | Lw { rt, .. }
        | Lwl { rt, .. }
        | Lwr { rt, .. }
        | Mfc0 { rt, rd: 0..=15 }
        | Mfc2 { rt, .. }
        | Cfc2 { rt, .. } => rt,
        _ => return None,
    };
    (r != p::Register::ZERO).then_some(r)
}

#[cfg(feature = "psx-r3000a-core")]
impl RegisterProfile for p::PsxR3000A {
    inline_encoding!();

    const RETAIN_INSTRUCTIONS: bool = true;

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
    fn result_mask(
        i: &p::Instruction,
        _: &u32,
        _: &p::Location,
        read: impl Fn(&p::Location) -> Option<u32>,
    ) -> Option<u32> {
        use p::{Instruction::*, Location::Gpr};
        match *i {
            Andi { immediate, .. } => Some(u32::from(immediate)),
            And { rs, rt, .. } => read(&Gpr(rs)).or_else(|| read(&Gpr(rt))),
            _ => None,
        }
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
            Location::{Gpr, Hi, Lo},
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
            And { rs, rt, .. } => reg(rs).and(reg(rt)),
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
            Mult { rs, rt } | Multu { rs, rt } | Div { rs, rt } | Divu { rs, rt } => {
                let (Constant(x), Constant(y)) = (reg(rs), reg(rt)) else {
                    return Unknown;
                };
                let (hi, lo) = if matches!(i, Mult { .. } | Multu { .. }) {
                    let bits = word_product(x, y, matches!(i, Mult { .. }));
                    ((bits >> 32) as u32, bits as u32)
                } else {
                    psx_divide(x, y, matches!(i, Div { .. }))
                };
                match location {
                    Hi => Constant(hi),
                    Lo => Constant(lo),
                    _ => Unknown,
                }
            }
            Mfhi { .. } => read(&Hi),
            Mflo { .. } => read(&Lo),
            Mthi { rs } if *location == Hi => reg(rs),
            Mtlo { rs } if *location == Lo => reg(rs),
            Sll { rt, shift, .. } => reg(rt).left(shift),
            Srl { rt, shift, .. } => reg(rt).right(shift),
            Sra { rt, shift, .. } => reg(rt).arithmetic_right(shift),
            Sllv { rt, rs, .. } | Srlv { rt, rs, .. } | Srav { rt, rs, .. } => {
                let Constant(count) = reg(rs) else {
                    return Unknown;
                };
                let n = (count & 31) as u8;
                match i {
                    Sllv { .. } => reg(rt).left(n),
                    Srlv { .. } => reg(rt).right(n),
                    _ => reg(rt).arithmetic_right(n),
                }
            }
            Jal { .. } | Jalr { .. } | Bltzal { .. } | Bgezal { .. } => {
                Constant(pc.wrapping_add(8))
            }
            _ => Unknown,
        }
    }
}

#[cfg(feature = "sh2-core")]
impl RegisterProfile for h::Sh2 {
    inline_encoding!();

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
    fn result_mask(
        i: &h::Instruction,
        _: &u32,
        _: &h::Location,
        read: impl Fn(&h::Location) -> Option<u32>,
    ) -> Option<u32> {
        use h::{Instruction::*, Location::Register};
        match *i {
            AndImm { imm } => Some(u32::from(imm)),
            And { rn, rm } => read(&Register(rn)).or_else(|| read(&Register(rm))),
            _ => None,
        }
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
            ExtsB { rm, .. } => read(&Register(rm)).signed_byte(),
            ExtsW { rm, .. } => read(&Register(rm)).signed_halfword(),
            ExtuB { rm, .. } => read(&Register(rm)).masked(0xff),
            ExtuW { rm, .. } => read(&Register(rm)).masked(0xffff),
            AndImm { imm } => read(&Register(h::Register::R0)).masked(u32::from(imm)),
            And { rn, rm } => read(&Register(rn)).and(read(&Register(rm))),
            Shll { rn } | Shal { rn } if *dest == SrField(h::SrField::T) => {
                read(&Register(rn)).right(31)
            }
            _ if *dest == SrField(h::SrField::T) => {
                compare_flags::sh2_t(i, |r| read(&Register(r)).constant()).into()
            }
            Shll { rn } | Shal { rn } => read(&Register(rn)).left(1),
            Shll2 { rn } => read(&Register(rn)).left(2),
            Shll8 { rn } => read(&Register(rn)).left(8),
            Shll16 { rn } => read(&Register(rn)).left(16),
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
