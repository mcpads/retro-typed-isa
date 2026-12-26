//! Zilog UM008011-0816 pp. 115–130, 281–293. PUSH decrements
//! twice, leaving the low byte at SP. EXX has no AF operand.
//! Define the expected preserved names from these register exchanges.
use program_analysis::frames::{Call, Contract, z80::verify};
use z80::{
    ByteRegister::{self as R, *},
    Instruction as I,
};
fn code(bytes: &[u8]) -> Vec<(u16, I)> {
    let mut ops = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let op = z80::decode_bytes(&bytes[i..]).unwrap();
        ops.push((0x4000 + i as u16, *op.instruction()));
        i += op.length();
    }
    ops
}
fn leaf(preserves: &[R]) -> Contract<'_, u16, R> {
    Contract {
        alignment: 1,
        returns: (),
        preserves,
        calls: &[],
    }
}
const MAIN: [R; 8] = [A, F, B, C, D, E, H, L];
const ALT: [R; 8] = [
    AlternateA, AlternateF, AlternateB, AlternateC, AlternateD, AlternateE, AlternateH, AlternateL,
];

#[test]
fn exx_and_ex_af_select_different_physical_registers_across_a_call() {
    for (op, swapped) in [(0xd9, 0xfc_u8), (0x08, 3)] {
        let body = code(&[op, 0xcd, 0, 0x20, op, 0xc9]);
        for mask in 0..=255u8 {
            let summary = std::array::from_fn::<_, 8, _>(|i| {
                if mask & (1 << i) != 0 {
                    ALT[i]
                } else {
                    MAIN[i]
                }
            });
            let calls = [Call {
                input: 1,
                target: 0x2000,
                returns: (),
                preserves: &summary,
            }];
            let c = Contract {
                calls: &calls,
                ..leaf(&MAIN)
            };
            assert_eq!(
                verify(&body, 0x4000, &c).is_ok(),
                mask == swapped,
                "op {op:#x}, mask {mask:#x}"
            );
        }
    }
}
#[test]
fn two_byte_saves_can_be_observed_one_byte_at_a_time() {
    // PUSH BC / INC SP / PUSH DE / INC SP / POP HL. Remaining
    // bytes are D at SP and B at SP+1, hence L=D and H=B.
    for (read_b, read_d, ok) in [(0x44, 0x55, true), (0x45, 0x54, false), (0x44, 0x54, false)] {
        let ops = code(&[0xc5, 0x33, 0xd5, 0x33, 0xe1, read_b, read_d, 0xc9]);
        let result = verify(&ops, 0x4000, &leaf(&[B, D]));
        assert_eq!(result.is_ok(), ok, "{result:?}");
        if let Ok(p) = result {
            assert_eq!(p.peak, 3);
        }
    }
    // Reallocating a discarded byte gives no proof of its old identity.
    assert!(verify(&code(&[0xc5, 0x33, 0x3b, 0xc1, 0xc9]), 0x4000, &leaf(&[C])).is_err());
    verify(&code(&[0xc5, 0x33, 0x3b, 0xc1, 0xc9]), 0x4000, &leaf(&[B])).unwrap();
}
#[test]
fn exchange_at_sp_requires_two_live_private_bytes() {
    for prefix in [&[][..], &[0xdd], &[0xfd]] {
        // PUSH qq / LD qq,0 / EX (SP),qq / INC SP / INC SP / RET
        let body = [
            prefix,
            &[0xe5],
            prefix,
            &[0x21, 0, 0],
            prefix,
            &[0xe3, 0x33, 0x33, 0xc9],
        ]
        .concat();
        let c = leaf(&[H, L, IxHigh, IxLow, IyHigh, IyLow]);
        verify(&code(&body), 0x4000, &c).unwrap();
        for opening in [&[][..], &[0x3b]] {
            let unsafe_body = [opening, prefix, &[0xe3, 0xc9]].concat();
            assert!(verify(&code(&unsafe_body), 0x4000, &c).is_err());
        }
    }
}
#[test]
fn complete_pairs_including_f_have_to_survive_all_paths() {
    let c = leaf(&[A, F, AlternateA, AlternateF]);
    for bytes in [&[0xf5, 0xaf, 0xf1, 0xc9][..], &[0x08, 0x08, 0xc9]] {
        verify(&code(bytes), 0x4000, &c).unwrap();
    }
    for bytes in [
        &[0x37, 0xc9][..],
        &[0x20, 1, 0x08, 0xc9],
        &[0x08, 0x37, 0x08, 0xc9],
        &[0xf1, 0xc9],
        &[0x31, 0, 0x80, 0xc9],
        &[0x77, 0xc9],
        &[0xed, 0x4d],
        &[0xc0, 0xc9],
    ] {
        assert!(verify(&code(bytes), 0x4000, &c).is_err(), "{bytes:x?}");
    }
}
#[test]
fn rst_and_call_use_their_exact_vector_and_each_push_two_bytes() {
    for (instruction, target) in [(&[0xcd, 0x34, 0x12][..], 0x1234), (&[0xef], 0x28)] {
        let ops = code(&[&[0xf5], instruction, &[0xf1, 0xc9]].concat());
        for t in [target, target + 1] {
            let calls = [Call {
                input: 1,
                target: t,
                returns: (),
                preserves: &[],
            }];
            let c = Contract {
                calls: &calls,
                alignment: 2,
                ..leaf(&[A, F])
            };
            let result = verify(&ops, 0x4000, &c);
            assert_eq!(result.is_ok(), t == target, "{result:?}");
            if let Ok(p) = result {
                assert_eq!(p.peak, 4);
                assert_eq!(p.calls, [(1, 2)]);
            }
        }
    }
}
