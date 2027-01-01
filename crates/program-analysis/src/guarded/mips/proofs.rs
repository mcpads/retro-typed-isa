//! IDT R30xx Appendix A and MIPS32 Vol. II, BEQ through BNE(L).
//! Check signed predicates by bit 31 and equality by the difference
//! bits. No predicate receives a binding for register zero.
use super::Guard;
use crate::RegisterProfile;
#[cfg(feature = "allegrex-core")]
use typed_isa_core::StaticSemantics;

struct Inputs {
    s: u8,
    t: u8,
    words: [Option<u32>; 2],
}

impl Inputs {
    fn any() -> Self {
        Self {
            s: kani::any::<u8>() & 31,
            t: kani::any::<u8>() & 31,
            words: kani::any(),
        }
    }

    fn read(&self, i: u8) -> Option<u32> {
        match i {
            0 => None,
            _ if i == self.s => self.words[0],
            _ if i == self.t => self.words[1],
            _ => None,
        }
    }

    fn word(&self, i: u8) -> Option<u32> {
        if i == 0 { Some(0) } else { self.read(i) }
    }

    fn same(&self) -> Option<bool> {
        if self.s == self.t {
            return Some(true);
        }
        Some(self.word(self.s)? ^ self.word(self.t)? == 0)
    }

    fn negative(&self) -> Option<bool> {
        Some(self.word(self.s)? >> 31 == 1)
    }

    fn positive(&self) -> Option<bool> {
        Some((1..=0x7fff_ffff).contains(&self.word(self.s)?))
    }
}

#[cfg(feature = "psx-r3000a-core")]
#[kani::proof]
fn psx_integer_branches() {
    use psx_r3000a::{Instruction::*, Location, PsxR3000A, Register};
    let input = Inputs::any();
    let rs = Register::new(input.s).unwrap();
    let rt = Register::new(input.t).unwrap();
    let target = 12;
    let test = |ins| {
        PsxR3000A::branch(&ins, 0, |l| match l {
            Location::Gpr(r) => input.read(r.index()),
            _ => None,
        })
    };
    assert_eq!(test(Beq { rs, rt, target }), input.same());
    assert_eq!(test(Bne { rs, rt, target }), input.same().map(|b| !b));
    assert_eq!(test(Bgtz { rs, target }), input.positive());
    assert_eq!(test(Blez { rs, target }), input.positive().map(|b| !b));
    assert_eq!(test(Bltz { rs, target }), input.negative());
    assert_eq!(test(Bgez { rs, target }), input.negative().map(|b| !b));
    assert_eq!(test(Bltzal { rs, target }), input.negative());
    assert_eq!(test(Bgezal { rs, target }), input.negative().map(|b| !b));
}

#[cfg(feature = "allegrex-core")]
#[kani::proof]
fn allegrex_integer_branches() {
    use allegrex::{
        Allegrex, EqualityCondition::*, FloatingBranchCondition, GeneralRegister as R,
        Instruction::*, Location, SignCondition::*,
    };
    let input = Inputs::any();
    let left = R::new(input.s).unwrap();
    let right = R::new(input.t).unwrap();
    let likely: bool = kani::any();
    let target = 12;
    let test = |ins| {
        Allegrex::branch(&ins, 0, |l| match l {
            Location::GeneralRegister(r) => input.read(r.index()),
            _ => None,
        })
    };
    let pair = |condition| {
        test(EqualityBranch {
            condition,
            likely,
            left,
            right,
            target,
        })
    };
    let sign = |condition, link| {
        test(SignBranch {
            condition,
            likely,
            link,
            source: left,
            target,
        })
    };
    assert_eq!(pair(Equal), input.same());
    assert_eq!(pair(NotEqual), input.same().map(|b| !b));
    assert_eq!(sign(GreaterThanZero, false), input.positive());
    assert_eq!(
        sign(LessThanOrEqualZero, false),
        input.positive().map(|b| !b)
    );
    let link = left != R::RA && kani::any();
    assert_eq!(sign(LessThanZero, link), input.negative());
    assert_eq!(
        sign(GreaterThanOrEqualZero, link),
        input.negative().map(|b| !b)
    );
    let condition = if kani::any() {
        FloatingBranchCondition::False
    } else {
        FloatingBranchCondition::True
    };
    assert_eq!(
        test(FloatingBranch {
            condition,
            likely,
            target
        }),
        None
    );
}

// Link value given a link write. The separate raw-word comparisons
// observe whether the write actually occurs, even on the false arm.
// Include wrapped PCs, likely forms on PSP and an incoming PS1 r31.
#[kani::proof]
fn mips_branch_links() {
    let pc = kani::any::<u32>() & !3;
    let expected = Some((u64::from(pc) + 8) as u32);
    let negative: bool = kani::any();
    #[cfg(feature = "psx-r3000a-core")]
    {
        use psx_r3000a::{Instruction::*, Location::Gpr, PsxR3000A, Register};
        let rs = Register::RA;
        let ins = if negative {
            Bltzal { rs, target: pc }
        } else {
            Bgezal { rs, target: pc }
        };
        assert_eq!(PsxR3000A::constant(&ins, &pc, &Gpr(rs), |_| None), expected);
    }
    #[cfg(feature = "allegrex-core")]
    {
        use allegrex::{
            Allegrex, AnalysisPoint, GeneralRegister as R, Instruction,
            Location::GeneralRegister as G, SignCondition::*, VfpuPrefixState,
        };
        let at = AnalysisPoint::new(pc, VfpuPrefixState::inactive());
        let ins = Instruction::SignBranch {
            condition: if negative {
                LessThanZero
            } else {
                GreaterThanOrEqualZero
            },
            likely: kani::any(),
            link: true,
            source: R::A0,
            target: pc,
        };
        assert_eq!(Allegrex::constant(&ins, &at, &G(R::RA), |_| None), expected);
    }
}

// MIPS32 Vol. II MOVZ and MOVN. Three arbitrary words and r0 realize
// every alias pattern among rs, rt and rd. Hide any subset of the inputs
// and require each claimed output to agree with the concrete selection.
#[cfg(feature = "allegrex-core")]
#[kani::proof]
#[kani::unwind(5)]
fn allegrex_conditional_moves() {
    use allegrex::{
        Allegrex, AnalysisPoint, ConditionalMoveCondition::*, GeneralRegister as R, Instruction,
        Location::GeneralRegister as G, VfpuPrefixState,
    };
    let reg = || R::new(kani::any::<u8>() & 3).unwrap();
    let (rs, rt, rd) = (reg(), reg(), reg());
    let [x, y, z]: [u32; 3] = kani::any();
    let value = |r: R| [0, x, y, z][usize::from(r.index())];
    let visible = kani::any::<u8>() & 0b1110;
    let read = |l: &allegrex::Location| match *l {
        G(r) if visible & (1 << r.index()) != 0 => Some(value(r)),
        _ => None,
    };
    let nonzero: bool = kani::any();
    let ins = Instruction::ConditionalMove {
        condition: if nonzero { Nonzero } else { Zero },
        source: rs,
        condition_register: rt,
        destination: rd,
    };
    let at = AnalysisPoint::new(0, VfpuPrefixState::inactive());
    let facts = Allegrex::semantics(&ins, &at).unwrap();
    let result = if facts.may_write::<Allegrex>(&G(rd)) {
        Allegrex::written(&ins, &at, &facts, 0, &G(rd), read)
    } else if rd == R::ZERO {
        Some(0)
    } else {
        read(&G(rd))
    };
    let expected = if rd != R::ZERO && (value(rt) != 0) == nonzero {
        value(rs)
    } else {
        value(rd)
    };
    if visible == 0b1110 || result.is_some() {
        assert_eq!(result, Some(expected));
    }
}

// PS1 COP0 register selector bit 4 chooses the absent bank. For all
// load forms, suppressing the destination at r0 also suppresses its
// readiness obligation. This does not erase a memory operand.
#[cfg(feature = "psx-r3000a-core")]
#[kani::proof]
fn psx_delayed_destination() {
    use psx_r3000a::{Instruction::*, Register};
    let index = kani::any::<u8>() & 31;
    let rt = Register::new(index).unwrap();
    let rd = kani::any::<u8>() & 31;
    let base = Register::new(kani::any::<u8>() & 31).unwrap();
    let offset = kani::any();
    let code = kani::any::<u8>() % 10;
    let ins = match code {
        0 => Lb { rt, base, offset },
        1 => Lbu { rt, base, offset },
        2 => Lh { rt, base, offset },
        3 => Lhu { rt, base, offset },
        4 => Lw { rt, base, offset },
        5 => Lwl { rt, base, offset },
        6 => Lwr { rt, base, offset },
        7 => Mfc0 { rt, rd },
        8 => Mfc2 { rt, rd },
        _ => Cfc2 { rt, rd },
    };
    let destination = (index != 0 && (code != 7 || rd & 16 == 0)).then_some(index);
    assert_eq!(crate::pending_load(&ins).map(|r| r.index()), destination);
}

// A forwarded merge input changes only rt. Changing the base to that
// same register must not make the address eligible for forwarding.
#[cfg(feature = "psx-r3000a-core")]
#[kani::proof]
fn psx_merge_only() {
    use psx_r3000a::{Instruction::*, PsxR3000A, Register};
    let reg = || Register::new(kani::any::<u8>() & 31).unwrap();
    let (a, b, base) = (reg(), reg(), reg());
    let first = kani::any::<u8>() % 3;
    let left: bool = kani::any();
    let make = |rt, base, kind| {
        let offset = kani::any();
        match kind {
            0 => Lwl { rt, base, offset },
            1 => Lwr { rt, base, offset },
            _ => Lw { rt, base, offset },
        }
    };
    let allowed = a.index() != 0
        && b.index() == a.index()
        && base.index() != b.index()
        && ((first == 0 && !left) || (first == 1 && left));
    assert_eq!(
        PsxR3000A::forwards(&make(a, reg(), first), &make(b, base, u8::from(!left))),
        allowed
    );
}
