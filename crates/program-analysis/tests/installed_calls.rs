//! Expectations are manual encodings or fixed words from the architecture
//! cases. No expected image is produced by the encoder being checked.

#[cfg(feature = "sh2-core")]
#[test]
fn one_mapping_covers_every_definition_slot_and_literal() {
    use program_analysis::{
        calls::{Function, verify_sh2_with_literals},
        memory::{ImagePart, OutputError as E},
    };
    use sh2::Instruction::{Nop, Rts};

    // Keep no reference to the caller's code, literals or order of discovery.
    let proof = {
        let code = [(0x2000, Rts), (0x2002, Nop)];
        let other = [(0x1000, Rts), (0x1002, Nop)];
        verify_sh2_with_literals(
            &[
                Function::new(0x2000, &code, Default::default()),
                Function::external(0x8000, Default::default()),
                Function::new(0x1000, &other, Default::default()),
            ],
            4,
            &[(0x3000, [0, 1, 2, 3])],
            |_| false,
        )
        .unwrap()
    };
    let bytes = [0, 11, 0, 9, 0, 11, 0, 9, 0, 1, 2, 3];
    let map = |a: u32| match a {
        0x1000..=0x1003 => Some((a - 0x1000) as usize),
        0x2000..=0x2003 => Some((a - 0x2000 + 4) as usize),
        0x3000..=0x3003 => Some((a - 0x3000 + 8) as usize),
        _ => None,
    };
    proof.check_output(&bytes, map).unwrap();
    for (address, first, offset) in [(0x1000, 0x2000, 4), (0x3000, 0x1002, 2)] {
        let overlap = |a| if a == address { Some(offset) } else { map(a) };
        assert_eq!(
            proof.check_output(&bytes, overlap),
            Err(E::Collision {
                first,
                second: address,
                offset
            })
        );
    }
    assert_eq!(
        proof.check_output(&bytes, |a| if a == 0x1003 { None } else { map(a) }),
        Err(E::Unmapped {
            part: ImagePart::Instruction(3),
            address: 0x1003
        })
    );
    assert_eq!(
        proof.check_output(&bytes[..11], map),
        Err(E::Outside {
            part: ImagePart::Literal(0x3000),
            address: 0x3003,
            offset: 11
        })
    );
    let mut changed = bytes;
    // SETT is a valid instruction the same size as NOP.
    changed[7] = 0x18;
    assert_eq!(
        proof.check_output(&changed, map),
        Err(E::Mismatch {
            part: ImagePart::Instruction(1),
            address: 0x2003,
            offset: 7,
            expected: 9,
            actual: 0x18
        })
    );
}

#[cfg(feature = "sh4-core")]
#[test]
fn profile_selection_keeps_little_endian_slots() {
    use program_analysis::calls::{Function, verify_sh4_with_literals};
    use sh4::{
        FpscrState, FpuPrecision as Pr, FpuTransferSize as Sz,
        Instruction::{Nop, Rts},
    };
    let code = [(0, Rts), (2, Nop)];
    for pr in [Pr::Single, Pr::Double] {
        for sz in [Sz::Single, Sz::Pair] {
            let proof = verify_sh4_with_literals(
                &[Function::new(0, &code, Default::default())],
                FpscrState::new(pr, sz),
                4,
                &[],
                |_| false,
            )
            .unwrap();
            proof
                .check_output(&[11, 0, 9, 0], |a| Some(a as usize))
                .unwrap();
            assert!(
                proof
                    .check_output(&[0, 11, 0, 9], |a| Some(a as usize))
                    .is_err()
            );
        }
    }
}

#[cfg(feature = "sm83-core")]
#[test]
fn conditional_return_and_continuation_are_not_synthetic_bytes() {
    use program_analysis::calls::sm83::{Contract, verify};
    use sm83::{
        Condition::Z,
        Instruction::{Jump, Return, ReturnIf},
    };
    let proof = verify(
        &[(0x4000, ReturnIf(Z)), (0x4001, Return)],
        0x4000,
        &Contract {
            stack_bytes: 2,
            return_offset: Some(0),
            ..Default::default()
        },
        |_, _| false,
    )
    .unwrap();
    let map = |pc: u16| Some(usize::from(pc - 0x4000));
    assert_eq!(
        proof.check_output(&[0, 0xc9], map),
        Err(program_analysis::memory::OutputError::Mismatch {
            part: program_analysis::memory::ImagePart::Instruction(0),
            address: 0x4000,
            offset: 0,
            expected: 0xc8,
            actual: 0,
        })
    );
    proof.check_output(&[0xc8, 0xc9], map).unwrap();
    let inline = verify(
        &[(0x4000, Jump(0x5000))],
        0x4000,
        &Contract {
            continuations: &[0x5000],
            ..Default::default()
        },
        |_, _| false,
    )
    .unwrap();
    inline.check_output(&[0xc3, 0, 0x50], map).unwrap();
    assert!(inline.check_output(&[0xc3, 0, 0x51], map).is_err());
}

#[cfg(feature = "allegrex-core")]
#[test]
fn exact_source_requires_the_declared_instruction_even_for_aliases() {
    use allegrex::{GeneralRegister as R, Instruction as I, ShiftOperation};
    use program_analysis::{
        calls::{Function, verify_allegrex},
        memory::OutputError,
    };
    let check = |slot| {
        let code = [
            (
                0,
                I::JumpRegister {
                    source: R::RA,
                    link: None,
                },
            ),
            (4, slot),
        ];
        let p = verify_allegrex(&[Function::new(0, &code, Default::default())], 16, |_| {
            false
        })
        .unwrap();
        p.check_output(&[8, 0, 0xe0, 3, 0, 0, 0, 0], |a| Some(a as usize))
    };
    check(I::Nop).unwrap();
    assert_eq!(
        check(I::ShiftImmediate {
            operation: ShiftOperation::LeftLogical,
            destination: R::ZERO,
            source: R::ZERO,
            amount: 0
        }),
        Err(OutputError::Decode(1))
    );
}

#[cfg(feature = "psx-r3000a-core")]
#[test]
fn the_same_call_site_and_contract_cannot_substitute_a_different_callee_body() {
    use program_analysis::{
        calls::{Function, verify_psx},
        memory::{ImagePart, OutputError},
    };
    use psx_r3000a::decode_word;
    // ADDIU sp,-8 / SW ra,4(sp) / JAL 0x2000 / NOP / LW ra,4(sp)
    // ADDIU sp,8 (load delay) / JR ra / NOP. Child returns a constant
    // in the slot. The same register contract admits either constant.
    let caller = [
        0x27bd_fff8,
        0xafbf_0004,
        0x0c00_0800,
        0,
        0x8fbf_0004,
        0x27bd_0008,
        0x03e0_0008,
        0,
    ];
    let place = |at: u32, words: &[u32]| {
        words
            .iter()
            .enumerate()
            .map(|(n, &w)| {
                let pc = at + 4 * n as u32;
                (pc, decode_word(w, pc).unwrap())
            })
            .collect::<Vec<_>>()
    };
    let root = place(0x1000, &caller);
    let verify = |constant: u32| {
        let body = place(0x2000, &[0x03e0_0008, 0x2402_0000 | constant]);
        verify_psx(
            &[
                Function::new(0x1000, &root, Default::default()),
                Function::new(0x2000, &body, Default::default()),
            ],
            8,
            |_| false,
        )
        .unwrap()
    };
    let image = caller
        .into_iter()
        .chain([0x03e0_0008, 0x2402_0002])
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let map = |pc| match pc {
        0x1000..=0x101f => Some((pc - 0x1000) as usize),
        0x2000..=0x2007 => Some((pc - 0x2000 + 32) as usize),
        _ => None,
    };
    verify(2).check_output(&image, map).unwrap();
    assert_eq!(
        verify(1).check_output(&image, map),
        Err(OutputError::Mismatch {
            part: ImagePart::Instruction(9),
            address: 0x2004,
            offset: 36,
            expected: 1,
            actual: 2
        })
    );
}

#[cfg(feature = "r5900")]
#[test]
fn ee_word_order_and_the_last_return_slot_byte_are_checked() {
    use program_analysis::calls::wide::{Function, verify_r5900};
    let code = [
        (0, r5900::decode_word(0x03e0_0008, 0).unwrap()),
        (4, r5900::decode_word(0, 4).unwrap()),
    ];
    let proof = verify_r5900(&[Function::new(0, &code, Default::default())], 16).unwrap();
    let map = |pc| Some(pc as usize);
    proof
        .check_output(&[8, 0, 0xe0, 3, 0, 0, 0, 0], map)
        .unwrap();
    assert!(
        proof
            .check_output(&[8, 0, 0xe0, 3, 0, 0, 0, 1], map)
            .is_err()
    );
}

#[cfg(feature = "vr4300")]
#[test]
fn high_pc_bits_distinguish_identical_definitions() {
    use program_analysis::{
        calls::wide::{Function, verify_vr4300},
        memory::OutputError,
    };
    use vr4300::{StatusFr, decode_word};
    let high = 0xffff_ffff_8000_1000;
    let low = 0x8000_1000;
    for fr in [StatusFr::Zero, StatusFr::One] {
        let leaf = |pc: u64| {
            [
                (pc, decode_word(0x03e0_0008, pc, fr).unwrap()),
                (pc + 4, decode_word(0, pc + 4, fr).unwrap()),
            ]
        };
        let proof = verify_vr4300(
            &[
                Function::new(high, &leaf(high), Default::default()),
                Function::new(low, &leaf(low), Default::default()),
            ],
            16,
            fr,
        )
        .unwrap();
        let image = [3, 0xe0, 0, 8, 0, 0, 0, 0, 3, 0xe0, 0, 8, 0, 0, 0, 0];
        proof
            .check_output(&image, |pc| {
                Some((if pc >= high { pc - high } else { 8 + pc - low }) as usize)
            })
            .unwrap();
        assert_eq!(
            proof.check_output(&image, |pc| Some((pc & 7) as usize)),
            Err(OutputError::Collision {
                first: high,
                second: low,
                offset: 0
            })
        );
    }
}
