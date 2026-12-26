//! IDT R30xx Appendix A, MULT, MULTU, DIV, DIVU, MFHI, MFLO, MTHI, MTLO.
//! PSX-SPX "Multiply/divide" supplies the divide exceptions
//! and cancellation rule specific to the PlayStation.
use program_analysis::{
    Definition::Write, RegisterAnalysis, RegisterValue::Constant, verify_value_paths_with_inputs,
};
use psx_r3000a::{
    Instruction as I,
    Location::{Gpr, Hi, Lo},
    PsxR3000A as Cpu, Register as R,
};
use typed_isa_core::PathAction::{Continue, Exit};

#[test]
fn an_interrupted_product_cannot_supply_the_companion_word() {
    for (replace, copy, dest, other) in [
        (I::Mthi { rs: R::A1 }, I::Mflo { rd: R::T0 }, Hi, Lo),
        (I::Mtlo { rs: R::A1 }, I::Mfhi { rd: R::T0 }, Lo, Hi),
    ] {
        let code = [
            (
                0,
                I::Multu {
                    rs: R::A0,
                    rt: R::A1,
                },
            ),
            (4, replace),
            (8, copy),
            (12, I::nop()),
        ];
        let f = RegisterAnalysis::<Cpu>::analyze_with_inputs(
            &code,
            0,
            &[Hi, Lo, Gpr(R::A0), Gpr(R::A1), Gpr(R::T0)],
            &[(Gpr(R::A0), 0x8000_0001), (Gpr(R::A1), 5)],
        )
        .unwrap();
        let companion = f.before(2, &other).unwrap();
        assert_eq!(companion.constant, None);
        assert_eq!(companion.definitions, [Write(0), Write(1)].into());
        assert_eq!(f.before(2, &dest).unwrap().constant, Some(5));
        assert_eq!(f.before(3, &Gpr(R::T0)).unwrap().constant, None);
    }
}

#[test]
fn signed_and_unsigned_halves_and_playstation_divide_exceptions() {
    let mult = I::Mult {
        rs: R::A0,
        rt: R::A1,
    };
    let multu = I::Multu {
        rs: R::A0,
        rt: R::A1,
    };
    let div = I::Div {
        rs: R::A0,
        rt: R::A1,
    };
    let divu = I::Divu {
        rs: R::A0,
        rt: R::A1,
    };
    for (op, a, b, hi, lo) in [
        (&mult, 0xffff_ffff, 2, 0xffff_ffff, 0xffff_fffe),
        (&multu, 0xffff_ffff, 2, 1, 0xffff_fffe),
        (&mult, 0x8000_0000, 0x8000_0000, 0x4000_0000, 0),
        (&multu, 0xffff_ffff, 0xffff_ffff, 0xffff_fffe, 1),
        (&div, (-7i32) as u32, 3, u32::MAX, (-2i32) as u32),
        (&div, 7, (-3i32) as u32, 1, (-2i32) as u32),
        (&divu, u32::MAX, 2, 1, 0x7fff_ffff),
        (&div, 0x8000_0000, u32::MAX, 0, 0x8000_0000),
        (&div, 0, 0, 0, u32::MAX),
        (&div, 7, 0, 7, u32::MAX),
        (&div, 0xffff_ffff, 0, 0xffff_ffff, 1),
        (&divu, 0x8000_0000, 0, 0x8000_0000, u32::MAX),
    ] {
        let code = [
            (0, op.clone()),
            (4, I::Mfhi { rd: R::T0 }),
            (8, I::Mflo { rd: R::T1 }),
            (12, I::Jr { rs: R::RA }),
            (16, I::nop()),
        ];
        verify_value_paths_with_inputs::<Cpu, _, _>(
            &code,
            0,
            &[Hi, Lo, Gpr(R::A0), Gpr(R::A1), Gpr(R::T0), Gpr(R::T1)],
            &[(Gpr(R::A0), a), (Gpr(R::A1), b)],
            (),
            |step, _, _, after| {
                if step.index == 4 {
                    for (r, expected) in [(Hi, hi), (Lo, lo), (Gpr(R::T0), hi), (Gpr(R::T1), lo)] {
                        assert_eq!(
                            after.get(&r),
                            Constant(expected),
                            "{op:?} {a:x} {b:x} {r:?}"
                        );
                    }
                    return Ok::<_, ()>(Exit);
                }
                Ok(Continue)
            },
        )
        .unwrap();
    }
}

#[test]
fn word_shifts_take_the_low_five_count_bits_including_zero() {
    // SLLV / SRLV / SRAV t0,a0,a1, followed by SRA t1,a0,31
    let x = 0x8000_0001;
    for (amount, results) in [
        (32, [x, x, x]),
        (33, [2, 0x4000_0000, 0xc000_0000]),
        (u32::MAX, [0x8000_0000, 1, u32::MAX]),
    ] {
        for (op, expected) in [4, 6, 7].into_iter().zip(results) {
            let code = [
                (0, psx_r3000a::decode_word(0x00a4_4000 | op, 0).unwrap()),
                (4, psx_r3000a::decode_word(0x0004_4fc3, 4).unwrap()),
            ];
            let f = RegisterAnalysis::<Cpu>::analyze_with_inputs(
                &code,
                0,
                &[Gpr(R::A0), Gpr(R::A1), Gpr(R::T0), Gpr(R::T1)],
                &[(Gpr(R::A0), x), (Gpr(R::A1), amount)],
            )
            .unwrap();
            assert_eq!(f.after(0, &Gpr(R::T0)).unwrap().constant, Some(expected));
            assert_eq!(f.after(1, &Gpr(R::T1)).unwrap().constant, Some(u32::MAX));
        }
    }
}
