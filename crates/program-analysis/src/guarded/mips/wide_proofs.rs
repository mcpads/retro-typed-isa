//! Compare predicate selection with full doubleword relations. Partial
//! EE operands are sets of completions of a 64-bit mask. The signed
//! ordering biased by 2^63 is the ordinary unsigned ordering.
use super::Guard;

#[cfg(feature = "vr4300")]
#[kani::proof]
fn vr_sign_extended_branches() {
    use vr4300::{
        EqualityCondition as E, GeneralRegister as R, Instruction as I,
        Location::GeneralRegister as G, SignCondition as C, Vr4300Fr0, Vr4300Fr1,
    };
    let (a, b): (u32, u32) = kani::any();
    let read = |l: &_| {
        if *l == G(R::A0) {
            Some(a)
        } else if *l == G(R::A1) {
            Some(b)
        } else {
            None
        }
    };
    let likely: bool = kani::any();
    let linked: bool = kani::any();
    let check = |ins, expected: bool| {
        assert_eq!(Vr4300Fr0::branch(&ins, 0, read), Some(expected));
        assert_eq!(Vr4300Fr1::branch(&ins, 0, read), Some(expected));
    };
    let equality = |condition| I::EqualityBranch {
        condition,
        left: R::A0,
        right: R::A1,
        likely,
        target: 12,
    };
    let sign = |condition, link| I::SignBranch {
        condition,
        source: R::A0,
        likely,
        target: 12,
        link,
    };
    let x = crate::profiles::vr4300::extend(a);
    let y = crate::profiles::vr4300::extend(b);
    check(equality(E::Equal), x == y);
    check(equality(E::NotEqual), x != y);
    check(sign(C::LessThanZero, linked), x >> 63 == 1);
    check(sign(C::GreaterThanOrEqualZero, linked), x >> 63 == 0);
    check(sign(C::GreaterThanZero, false), (1..1 << 63).contains(&x));
    check(sign(C::LessThanOrEqualZero, false), x == 0 || x >= 1 << 63);
}

#[cfg(feature = "r5900")]
mod ee {
    use super::Guard;
    use r5900::{
        GeneralRegister as R, GeneralStorage, Instruction, InstructionForm as F, Location as L,
        Operands as O, R5900,
    };

    fn masked() -> (u64, u64) {
        let mask = match kani::any::<u8>() & 3 {
            0 => 0,
            1 => 0xffff_ffff,
            2 => 0xffff_ffff_0000_0000,
            _ => u64::MAX,
        };
        (kani::any(), mask)
    }

    fn read(l: &L, x: (u64, u64), y: (u64, u64)) -> Option<u32> {
        let L::General(GeneralStorage {
            register,
            byte_offset,
            byte_len: 4,
        }) = *l
        else {
            return None;
        };
        let (v, m) = match register {
            R::A0 => x,
            R::A1 => y,
            _ => return None,
        };
        let shift = 8 * u32::from(byte_offset);
        ((m >> shift) as u32 == u32::MAX).then_some((v >> shift) as u32)
    }

    #[kani::proof]
    fn equality_by_common_mask() {
        let (x, y) = (masked(), masked());
        let eq: bool = kani::any();
        let likely: bool = kani::any();
        let form = match (eq, likely) {
            (true, false) => F::Beq,
            (true, true) => F::Beql,
            (false, false) => F::Bne,
            (false, true) => F::Bnel,
        };
        let ins = Instruction::new(
            form,
            O::BranchTwo {
                left: R::A0,
                right: R::A1,
                target: 12,
            },
        )
        .unwrap();
        let common = x.1 & y.1;
        let conflict = (x.0 ^ y.0) & common != 0;
        let expected = (conflict || common == u64::MAX).then_some(eq != conflict);
        assert_eq!(R5900::branch(&ins, 0, |l| read(l, x, y)), expected);
    }

    // Use a concrete valuation for all operands. Hide independent words
    // from the analysis and require every answer to hold for the original
    // valuation. Four names suffice for every alias pattern including r0.
    #[kani::proof]
    fn conditional_move_completions() {
        let name = || R::new(kani::any::<u8>() & 3).unwrap();
        let (rd, rs, rt) = (name(), name(), name());
        let nonzero: bool = kani::any();
        let (x, y, z) = (masked(), masked(), masked());
        let value = |r: R| [(0, u64::MAX), x, y, z][usize::from(r.index())];
        let upper: bool = kani::any();
        let byte_offset = if upper { 4 } else { 0 };
        let project = |v: u64, offset: u8| (v >> (8 * u32::from(offset))) as u32;
        let visible = |l: &L| {
            let L::General(GeneralStorage {
                register,
                byte_offset,
                byte_len: 4,
            }) = *l
            else {
                return None;
            };
            let (v, m) = value(register);
            (project(m, byte_offset) == u32::MAX).then_some(project(v, byte_offset))
        };
        let result = super::super::ee::move_part(!nonzero, rd, rs, rt, upper, visible);
        let chosen = if rd != R::ZERO && (value(rt).0 != 0) == nonzero {
            rs
        } else {
            rd
        };
        if result.is_some() || x.1 & y.1 & z.1 == u64::MAX {
            assert_eq!(result, Some(project(value(chosen).0, byte_offset)));
        }
    }

    #[kani::proof]
    fn signed_endpoints() {
        let x = masked();
        let form = match kani::any::<u8>() & 3 {
            0 => F::Bgezall,
            1 => F::Bltzal,
            2 => F::Bgtzl,
            _ => F::Blez,
        };
        let ins = Instruction::new(
            form,
            O::BranchOne {
                source: R::A0,
                target: 12,
            },
        )
        .unwrap();
        let sign = 1 << 63;
        let least = (x.0 ^ sign) & x.1;
        let greatest = least | !x.1;
        let take = |n| match form {
            F::Bgezall => n >= sign,
            F::Bltzal => n < sign,
            F::Bgtzl => n > sign,
            _ => n <= sign,
        };
        let expected = (take(least) == take(greatest)).then_some(take(least));
        assert_eq!(R5900::branch(&ins, 0, |l| read(l, x, (0, 0))), expected);
    }
}
