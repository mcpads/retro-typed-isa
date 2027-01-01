//! Independent flag arithmetic and route boundaries from the Zilog CPU
//! User Manual UM008011-0816, instruction groups CP, SUB, ADD and JR.
use program_analysis::{RegisterAnalysis, RegisterProfile};
use z80::{
    AluOperation as Alu, ByteOperand as Op, ByteRegister as R, Condition, Flag as F,
    Instruction as I,
    Location::{self as L, ByteRegister as Reg, Flag},
    Register16, Z80,
};

#[test]
fn compare_all_unsigned_pairs_and_signed_overflows() {
    let op = I::AluR(Alu::Cp, Op::C);
    for a in 0u8..=255 {
        for b in 0u8..=255 {
            let read = |l: &L| match *l {
                Reg(R::A) => Some(a.into()),
                Reg(R::C) => Some(b.into()),
                _ => None,
            };
            for (flag, expect) in [
                (F::Zero, a == b),
                (F::Carry, a < b),
                (F::HalfCarry, (a & 15) < (b & 15)),
                (F::Sign, (a.wrapping_sub(b) as i8) < 0),
                (F::ParityOverflow, (a as i8).checked_sub(b as i8).is_none()),
                (F::Subtract, true),
            ] {
                assert_eq!(
                    Z80::constant(&op, &0, &Flag(flag), read),
                    Some(u32::from(expect)),
                    "CP {a:02x},{b:02x}: {flag:?}"
                );
            }
        }
    }
}

#[test]
fn compare_preserves_a_and_uncertain_reads_destroy_values() {
    let code = [
        (0x200, I::LdRRImm(Register16::Bc, 0x0280)),
        (0x203, I::LdRImm(Op::A, 0x7f)),
        (0x205, I::AluR(Alu::Cp, Op::C)),
        (0x206, I::JrCond(Condition::Nc, 1)),
        (0x208, I::Nop),
        (0x209, I::LdRR(Op::B, Op::IndirectHl)),
        (0x20a, I::Pop(z80::StackRegister::Af)),
        (0x20b, I::Nop),
    ];
    let regs = RegisterAnalysis::<Z80>::analyze(
        &code,
        0x200,
        &[
            Reg(R::B),
            Reg(R::C),
            Reg(R::A),
            Flag(F::Carry),
            Flag(F::Zero),
        ],
    )
    .unwrap();
    assert_eq!(regs.pair_before(3, Register16::Bc), Some(0x0280));
    assert_eq!(regs.before(3, &Reg(R::A)).unwrap().constant, Some(0x7f));
    assert_eq!(regs.condition_before(3, Condition::Nc), Some(false));
    assert_eq!(regs.condition_before(3, Condition::Nz), Some(true));
    assert_eq!(regs.graph().successors(3).unwrap().len(), 2);
    let end = (0..code.len())
        .find(|i| regs.graph().input_index(*i) == Some(7))
        .unwrap();
    assert_eq!(regs.pair_before(end, Register16::Bc), None);
    assert_eq!(regs.condition_before(end, Condition::C), None);
    assert_eq!(regs.before(end, &Reg(R::A)).unwrap().constant, None);
}

#[cfg(feature = "z80")]
use program_analysis::dispatch::{Z80ByteRoutes, Z80RouteError as Error};
#[cfg(feature = "z80")]
use z80::Assembler;

#[cfg(feature = "z80")]
fn routes(ops: &[I]) -> Result<Z80ByteRoutes, Error> {
    let mut asm = Assembler::new();
    for op in ops {
        asm.emit(*op);
    }
    Z80ByteRoutes::from_bytes(0x4000, asm.assemble(0x4000).unwrap().bytes())
}

#[test]
fn carry_arithmetic_uses_signed_overflow_and_unsigned_wrap() {
    for op in [Alu::Adc, Alu::Sbc] {
        let i = I::AluR(op, Op::B);
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                for carry in 0..=1i16 {
                    let read = |l: &L| match *l {
                        Reg(R::A) => Some(a.into()),
                        Reg(R::B) => Some(b.into()),
                        Flag(F::Carry) => Some(carry as u32),
                        _ => None,
                    };
                    let k = if op == Alu::Sbc { -1 } else { 1 };
                    let calc = |a: i16, b: i16| a + k * (b + carry);
                    let sum = calc(a.into(), b.into());
                    let signed = calc(i16::from(a as i8), i16::from(b as i8));
                    let half = calc((a & 15).into(), (b & 15).into());
                    for (l, x) in [
                        (Reg(R::A), sum as u8 as u32),
                        (Flag(F::Carry), u32::from(!(0..=255).contains(&sum))),
                        (
                            Flag(F::ParityOverflow),
                            u32::from(!(-128..=127).contains(&signed)),
                        ),
                        (Flag(F::HalfCarry), u32::from(!(0..=15).contains(&half))),
                    ] {
                        assert_eq!(
                            Z80::constant(&i, &0, &l, read),
                            Some(x),
                            "{op:?} {a} {b} {carry} {l:?}"
                        );
                    }
                }
            }
        }
    }
}

#[cfg(feature = "z80")]
#[test]
fn carried_zero_decides_before_the_next_compare() {
    let code = routes(&[
        I::JrCond(Condition::Nz, 5),
        I::LdRR(Op::A, Op::H),
        I::AluImm(Alu::Cp, 0x35),
        I::JrCond(Condition::Z, 3),
        I::Jp(0x6000),
        I::Jp(0x7000),
    ])
    .unwrap();
    assert_eq!(code.prove(&[]).unwrap_err(), Error::Condition(0x4000));
    assert_eq!(
        code.prove(&[(Flag(F::Zero), 1)]).unwrap_err(),
        Error::Condition(0x4005)
    );
    assert_eq!(
        code.prove(&[(Flag(F::Zero), 0)]).unwrap().destination,
        0x6000
    );
    for z in 0..=1 {
        for h in 0..=255 {
            let exit = code.prove(&[(Flag(F::Zero), z), (Reg(R::H), h)]).unwrap();
            assert_eq!(
                exit.destination,
                if z == 1 && h == 0x35 { 0x7000 } else { 0x6000 }
            );
            assert_eq!(exit.written(R::F), z == 1);
            assert!(exit.stored.is_none());
        }
    }
}

#[cfg(feature = "z80")]
#[test]
fn reject_unresolved_writes_and_ambiguous_inputs() {
    let store = I::LdRR(Op::IndirectHl, Op::B);
    let code = routes(&[store, I::LdRRImm(Register16::Hl, 0x8000)]).unwrap();
    let b = (Reg(R::B), 7);
    assert_eq!(code.prove(&[b, b]).unwrap_err(), Error::Input(1));
    for bad in [
        Reg(R::F),
        Reg(R::AlternateC),
        Flag(F::Carry),
        L::StackPointer,
    ] {
        assert_eq!(code.prove(&[(bad, 2)]).unwrap_err(), Error::Input(0));
    }
    assert_eq!(code.prove(&[]).unwrap_err(), Error::Store(0x4000));
    let exit = code.prove(&[b]).unwrap();
    assert_eq!(exit.stored, Some(7));
    assert_eq!(exit.pair(Register16::Hl), Some(0x8000));
    assert_eq!(exit.destination, 0x4004);
    for first in [store, I::LdRImm(Op::H, 0), I::LdRImm(Op::L, 0)] {
        assert!(matches!(
            routes(&[first, store]).unwrap().prove(&[b]),
            Err(Error::Store(_))
        ));
    }
}

#[cfg(feature = "z80")]
#[test]
fn reject_invalid_edges_unknown_effects_and_unreachable_bytes() {
    assert!(Z80ByteRoutes::from_bytes(0x1234, &[]).is_err());
    assert!(Z80ByteRoutes::from_bytes(0xffff, &[0]).is_err());
    assert!(Z80ByteRoutes::from_bytes(0x1200, &[0xcb]).is_err());
    for op in [
        I::LdAR,
        I::LdRA,
        I::Ret,
        I::Call(0x1234),
        I::JpHL,
        I::LdRR(Op::A, Op::IndirectHl),
        I::OutPortA(0),
        I::IncR(Op::IndirectHl),
        I::LdRRImm(Register16::Sp, 0),
    ] {
        assert_eq!(routes(&[op]).unwrap_err(), Error::Instruction(0x4000));
    }
    assert_eq!(
        routes(&[I::Jr(-2)]).unwrap_err(),
        Error::Edge(0x4000, 0x4000)
    );
    // Assemble a valid branch, then corrupt its destination on readback.
    let mut asm = Assembler::new();
    asm.emit(I::JpCond(Condition::C, 0x4003))
        .emit(I::LdRImm(Op::A, 0));
    let mut edited = asm.assemble(0x4000).unwrap().into_bytes();
    edited[..3].copy_from_slice(&z80::encode_bytes(&I::JpCond(Condition::C, 0x4004)).unwrap());
    assert_eq!(
        Z80ByteRoutes::from_bytes(0x4000, &edited).unwrap_err(),
        Error::Edge(0x4000, 0x4004)
    );
    assert_eq!(
        routes(&[I::Jp(0x1234), I::Nop]).unwrap_err(),
        Error::Inventory(0x4003)
    );
}

#[cfg(feature = "z80")]
#[test]
fn shift_carry_selects_the_high_half_of_a_word_table() {
    use z80::RotateShiftOperation::*;
    let check = |high| {
        routes(&[
            I::LdRImm(Op::B, 0),
            I::Rot(Sla, Op::C),
            I::Rot(high, Op::B),
            I::AddHLRR(Register16::Bc),
        ])
        .unwrap()
    };
    let correct = check(Rl);
    let missing_carry = check(Rlc);
    for index in 0..=255 {
        let inputs = [(Reg(R::H), 0x82), (Reg(R::L), 0xff), (Reg(R::C), index)];
        let expected = Some(0x82ff + u16::from(index) * 2);
        assert_eq!(
            correct.prove(&inputs).unwrap().pair(Register16::Hl),
            expected
        );
        assert_eq!(
            missing_carry.prove(&inputs).unwrap().pair(Register16::Hl) == expected,
            index < 128
        );
    }
    let r = routes(&[I::Rot(Rr, Op::C)])
        .unwrap()
        .prove(&[(Reg(R::C), 0xff)])
        .unwrap();
    assert_eq!(r.byte(R::C), None);
}

#[cfg(feature = "z80")]
#[test]
fn byte_rotates_and_shifts_supply_carry_and_parity() {
    use z80::RotateShiftOperation::*;
    for op in [Rlc, Rrc, Rl, Rr, Sla, Sra, Srl] {
        let proof = routes(&[I::Rot(op, Op::D)]).unwrap();
        for x in 0..=255u8 {
            for flag in 0..=1 {
                let result = proof
                    .prove(&[(Reg(R::D), x), (Flag(F::Carry), flag)])
                    .unwrap();
                let msb = x / 128;
                let lsb = x % 2;
                let low = (x % 128) * 2;
                let (n, c) = match op {
                    Rlc => (low + msb, msb),
                    Rrc => (x / 2 + 128 * lsb, lsb),
                    Rl => (low + flag, msb),
                    Rr => (x / 2 + 128 * flag, lsb),
                    Sla => (low, msb),
                    Sra => (x / 2 + msb * 128, lsb),
                    Srl => (x / 2, lsb),
                };
                assert_eq!(result.byte(R::D), Some(n));
                for (f, want) in [
                    (F::Carry, c != 0),
                    (F::Zero, n == 0),
                    (F::Sign, n >= 128),
                    (F::HalfCarry, false),
                    (F::Subtract, false),
                    (F::ParityOverflow, n.count_ones().is_multiple_of(2)),
                ] {
                    assert_eq!(result.flag(f), Some(want));
                }
            }
        }
    }
}

#[test]
fn daa_preserves_the_definition_of_n_from_the_binary_operation() {
    use program_analysis::Definition::Write;
    use std::collections::BTreeSet;
    use typed_isa_core::TypedIsa;
    // UM008011-0816, ADD, SUB and DAA. LD A,33h / ADD or SUB 11h / DAA / NOP.
    for (opcode, n) in [(0xc6, 0), (0xd6, 1)] {
        let image = [0x3e, 0x33, opcode, 0x11, 0x27, 0x00];
        let code = [0, 2, 4, 5].map(|offset| {
            let pc = 0x1000 + offset as u16;
            (
                pc,
                *Z80::decode_one(&image[offset..], &pc)
                    .unwrap()
                    .instruction(),
            )
        });
        let flag = Flag(F::Subtract);
        let analysis = RegisterAnalysis::<Z80>::analyze(&code, 0x1000, &[flag, Reg(R::A)]).unwrap();
        for index in [2, 3] {
            let reaching = analysis.before(index, &flag).unwrap();
            assert_eq!(
                reaching.constant,
                Some(n),
                "opcode {opcode:02x}, index {index}"
            );
            assert_eq!(reaching.definitions, BTreeSet::from([Write(1)]));
        }
    }
}

// Zilog UM008011-0816, pp. 124–126. AF and the three pairs have
// independent bank exchanges. Both directions see the old bank.
#[test]
fn exchange_banks_twice_preserves_bytes_but_does_not_invent_flag_inputs() {
    use R::*;
    let banks = [
        (A, AlternateA),
        (B, AlternateB),
        (C, AlternateC),
        (D, AlternateD),
        (E, AlternateE),
        (H, AlternateH),
        (L, AlternateL),
    ];
    let mut inputs = vec![];
    for (i, &(main, other)) in banks.iter().enumerate() {
        inputs.extend([(Reg(main), 0x10 + i as u32), (Reg(other), 0x80 + i as u32)]);
    }
    let carry = Flag(z80::Flag::Carry);
    let mut locations: Vec<_> = inputs.iter().map(|&(l, _)| l).collect();
    locations.push(carry);
    let code = [
        (0, I::Scf),
        (1, I::Exx),
        (2, I::ExAFAF),
        (3, I::Exx),
        (4, I::ExAFAF),
        (5, I::Ret),
    ];
    let f = RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0, &locations, &inputs).unwrap();
    for (i, &(main, other)) in banks.iter().enumerate() {
        for step in 1..=4 {
            let swapped = if i == 0 {
                step == 2 || step == 3
            } else {
                step == 1 || step == 2
            };
            let (a, b) = if swapped {
                (other, main)
            } else {
                (main, other)
            };
            assert_eq!(
                f.after(step, &Reg(a)).unwrap().constant,
                Some(0x10 + i as u32)
            );
            assert_eq!(
                f.after(step, &Reg(b)).unwrap().constant,
                Some(0x80 + i as u32)
            );
        }
    }
    assert_eq!(f.after(1, &carry).unwrap().constant, Some(1));
    assert_eq!(f.after(2, &carry).unwrap().constant, None);
    assert_eq!(f.after(4, &carry).unwrap().constant, None);
}

#[test]
fn exchange_does_not_copy_the_new_value_back_over_an_unknown_byte() {
    let (a, b) = (Reg(R::H), Reg(R::AlternateH));
    let f = RegisterAnalysis::<Z80>::analyze_with_inputs(
        &[(0, I::Exx), (1, I::Ret)],
        0,
        &[a, b],
        &[(a, 0x45)],
    )
    .unwrap();
    assert_eq!(f.before(1, &a).unwrap().constant, None);
    assert_eq!(f.before(1, &b).unwrap().constant, Some(0x45));
}
