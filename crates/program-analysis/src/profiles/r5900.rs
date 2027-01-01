//! EE scalar operation results occupy GPR bits 63..0. Keep two disjoint
//! physical words. An address uses the low one. The high one can prove the
//! WordValue precondition of ADDIU and other restricted operations.
use crate::RegisterProfile;
use ::r5900::{
    AnalysisPoint, GeneralRegister as R, GeneralStorage, Instruction, InstructionForm as F,
    Location as L, Operands as O, R5900,
};

pub(crate) fn lane(register: R, upper: bool) -> L {
    L::General(GeneralStorage {
        register,
        byte_offset: if upper { 4 } else { 0 },
        byte_len: 4,
    })
}

pub(crate) fn low(register: R) -> L {
    lane(register, false)
}

pub(crate) fn view(l: &L) -> Option<(R, bool)> {
    match *l {
        L::General(GeneralStorage {
            register,
            byte_offset: offset @ (0 | 4),
            byte_len: 4,
        }) => Some((register, offset == 4)),
        _ => None,
    }
}

impl RegisterProfile for R5900 {
    inline_encoding!();

    const RETAIN_INSTRUCTIONS: bool = true;

    fn tracks(l: &L) -> bool {
        view(l).is_some()
    }

    fn initial(l: &L) -> Option<u32> {
        matches!(view(l), Some((R::ZERO, _))).then_some(0)
    }

    fn entry_base(l: &L) -> bool {
        matches!(view(l), Some((r, false)) if r != R::ZERO)
    }

    fn accepts_input(_: &AnalysisPoint, l: &L, _: u32) -> bool {
        matches!(view(l), Some((r, _)) if r != R::ZERO)
    }

    fn slot(_: &Instruction, _: &AnalysisPoint) -> bool {
        // FlowGraph requires ordinary fallthrough and R5900::refine_delay_slot
        // checks the owner-specific restrictions, including branch-likely.
        true
    }

    fn constant(
        i: &Instruction,
        at: &AnalysisPoint,
        l: &L,
        read: impl Fn(&L) -> Option<u32>,
    ) -> Option<u32> {
        let (destination, upper) = view(l)?;
        let value = |r: R, high| {
            if r == R::ZERO {
                Some(0)
            } else {
                read(&lane(r, high))
            }
        };
        let lo = |r| value(r, false);
        let part = |r| value(r, upper);
        let double = |r| Some(u64::from(lo(r)?) | (u64::from(value(r, true)?) << 32));
        let word = |r| {
            let n = lo(r)?;
            (value(r, true)? == sign(n)).then_some(n)
        };
        let signed = |n| if upper { sign(n) } else { n };
        let half = |n: u64| if upper { (n >> 32) as u32 } else { n as u32 };
        let link = || half(u64::from(at.location.wrapping_add(8)));
        let form = i.form();
        Some(match *i.operands() {
            O::LoadUpper {
                destination: d,
                immediate,
            } if d == destination => signed(u32::from(immediate) << 16),
            O::SignedImmediate {
                destination: d,
                source: r,
                immediate,
            } if d == destination => match form {
                F::Addiu => signed(word(r)?.wrapping_add_signed(immediate.into())),
                F::Daddiu if !upper => lo(r)?.wrapping_add_signed(immediate.into()),
                F::Daddiu => half(double(r)?.wrapping_add_signed(immediate.into())),
                _ => return None,
            },
            O::UnsignedImmediate {
                destination: d,
                source: r,
                immediate,
            } if d == destination => {
                let mask = if upper { 0 } else { u32::from(immediate) };
                match form {
                    F::Andi if mask == 0 => 0,
                    F::Andi => part(r)? & mask,
                    F::Ori => part(r)? | mask,
                    F::Xori => part(r)? ^ mask,
                    _ => return None,
                }
            }
            O::ThreeGeneral {
                destination: d,
                left: a,
                right: b,
            } if d == destination => match form {
                F::Addu => signed(word(a)?.wrapping_add(word(b)?)),
                F::Subu => signed(word(a)?.wrapping_sub(word(b)?)),
                F::Daddu if !upper => lo(a)?.wrapping_add(lo(b)?),
                F::Dsubu if !upper => lo(a)?.wrapping_sub(lo(b)?),
                F::Daddu => half(double(a)?.wrapping_add(double(b)?)),
                F::Dsubu => half(double(a)?.wrapping_sub(double(b)?)),
                F::Or => part(a)? | part(b)?,
                F::Xor => part(a)? ^ part(b)?,
                F::Nor => !(part(a)? | part(b)?),
                F::And => part(a)? & part(b)?,
                F::Movz if b == R::ZERO => part(a)?,
                _ => return None,
            },
            O::ShiftImmediate {
                destination: d,
                source: r,
                amount,
            } if d == destination => {
                let n = amount.value();
                match form {
                    // EE pp. 104, 110 and 112. SLL permits non-word inputs.
                    F::Sll => signed(lo(r)? << n),
                    F::Sra => signed(((word(r)? as i32) >> n) as u32),
                    F::Srl => signed(word(r)? >> n),
                    F::Dsll if !upper => lo(r)? << n,
                    F::Dsll => half(double(r)? << n),
                    F::Dsrl => half(double(r)? >> n),
                    F::Dsra => half(((double(r)? as i64) >> n) as u64),
                    F::Dsll32 => {
                        if upper {
                            lo(r)? << n
                        } else {
                            0
                        }
                    }
                    F::Dsrl32 => {
                        if upper {
                            0
                        } else {
                            value(r, true)? >> n
                        }
                    }
                    F::Dsra32 => signed(((value(r, true)? as i32) >> n) as u32),
                    _ => return None,
                }
            }
            O::Jump { .. } if form == F::Jal && destination == R::RA => link(),
            O::JumpRegister { link: Some(d), .. } if d == destination => link(),
            O::BranchOne { .. }
                if destination == R::RA
                    && matches!(form, F::Bgezal | F::Bgezall | F::Bltzal | F::Bltzall) =>
            {
                link()
            }
            _ => return None,
        })
    }

    fn overlapping_constant(
        i: &Instruction,
        at: &AnalysisPoint,
        l: &L,
        written: &L,
        read: impl Fn(&L) -> Option<u32>,
    ) -> Option<u32> {
        // Only a complete scalar write is eligible. A partial, conditional,
        // packed or otherwise unknown write cannot preserve a cached value.
        let (r, _) = view(l)?;
        match written {
            L::General(GeneralStorage {
                register,
                byte_offset: 0,
                byte_len: 8,
            }) if *register == r => Self::constant(i, at, l, read),
            _ => None,
        }
    }
}

fn sign(n: u32) -> u32 {
    ((n as i32) >> 31) as u32
}
