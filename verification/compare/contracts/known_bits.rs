//! Both arms may reach the first call. Compare their projections
//! before the call, after a copy and after a push into the next frame.
use super::Rows;
use program_analysis::{
    KnownBits, RegisterAnalysis, RegisterValue,
    calls::{Contract, Function, RegionExit, VerifiedCallees},
};
use sh2::{Location::Register as G, Register as R, Sh2};

fn pair(fact: KnownBits, mask: u32) -> [u32; 2] {
    let answer = fact.masked(mask);
    [u32::from(answer.is_some()), answer.unwrap_or(0)]
}

pub(super) fn compare(rows: &mut Rows) {
    let masks = [0, 1, 14, 48, 255, 1 << 31, u32::MAX];
    let r9 = G(R::R9);
    let r4 = G(R::R4);
    for a in [0, 48, 85, 127, u32::MAX] {
        for b in [0, 1, 49, 85] {
            let words = [
                0xe900 | (a as u8 as u16), // MOV #a,R9
                0x8900,                    // BT 6
                0xe900 | b as u16,         // MOV #b,R9
                0xb00b,
                0x0009, // BSR 32, NOP
                0x6493, // MOV R9,R4
                0x2f46, // MOV.L R4,@-R15
                0xb017,
                0xe400, // BSR 64, MOV #0,R4
                0x000b,
                0x0009,
                0x000b,
                0x0009,
            ];
            let code: Vec<_> = [0, 2, 4, 6, 8, 10, 12, 14, 16, 32, 34, 64, 66]
                .into_iter()
                .zip(words.map(|w| sh2::decode_word(w).unwrap()))
                .collect();
            let mut prefix = code[..3].to_vec();
            prefix.push((6, sh2::Instruction::Nop));
            let normal = RegisterAnalysis::<Sh2>::analyze(&prefix, 0, &[r9]).unwrap();
            let join = (0..4)
                .find(|&i| normal.graph().input_index(i) == Some(3))
                .unwrap();
            let bits = normal.known_bits_before(join, &r9);
            assert_eq!(normal.known_bits_after(join, &r9), bits);
            for keep in [false, true] {
                let saved = [r9];
                let middle = Contract {
                    preserves: if keep { &saved } else { &[] },
                    ..Default::default()
                };
                let sink = Contract {
                    stack_arguments: 4,
                    ..Default::default()
                };
                let verified = VerifiedCallees::<Sh2>::verify(
                    &[
                        Function::new(32, &code[9..11], middle),
                        Function::new(64, &code[11..], sink),
                    ],
                    4,
                    &[],
                    |_| false,
                )
                .unwrap();
                let proof = verified
                    .verify_region(
                        Function::new(0, &code[..9], Contract::default()),
                        RegionExit::Call {
                            site: 14,
                            resume: 18,
                        },
                        &[],
                        |_| false,
                    )
                    .unwrap();
                let before = proof.inputs(6).unwrap().registers().known_bits(&r9);
                let after = proof.operands(10).unwrap().known_bits(&r9);
                assert_eq!(before, bits, "join of {a} and {b}");
                assert_eq!(
                    proof.operands(12).unwrap().known_bits(&r4),
                    after,
                    "copy at 10"
                );
                assert_eq!(
                    proof.inputs(14).unwrap().stack_word(0).unwrap().bits,
                    after,
                    "push at 12"
                );
                assert_eq!(
                    proof.operands(12).unwrap().known_bits(&r9),
                    KnownBits::UNKNOWN
                );
                for m in masks {
                    rows.check(
                        "known-call",
                        &[a, b, u32::from(keep), m],
                        pair(before, m).into_iter().chain(pair(after, m)),
                    );
                }
            }
        }
    }
    for (min, max) in [
        (0, 0),
        (0, 2),
        (48, 49),
        (3, 16),
        (0x7fff_fffe, 0x8000_0001),
        (u32::MAX - 2, u32::MAX),
    ] {
        let value = RegisterValue::<()>::UnsignedRange { min, max };
        for mask in masks {
            rows.check(
                "known-range",
                &[min, max, mask],
                value.known_bits().masked(mask),
            );
        }
    }
}
