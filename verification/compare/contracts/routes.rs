//! R30xx Appendix A, SH-2 §6, MC68000 PRM §2 and Zilog UM0080.
//! The fixtures specify instruction placement and data bytes separately.
use super::Rows;
use program_analysis::dispatch::*;

fn lookup(n: u32, variant: u32) -> Vec<u32> {
    use psx_r3000a::{Instruction as I, Register as R};
    let base = match variant {
        9 => u32::MAX - 7,
        10 => 0x200 - 4 * (n - 1),
        _ => 0x400,
    };
    let mut expected = (0..n)
        .map(|i| [0x8000_1000, 0x8000_1010, 0x8000_1020][i as usize % 3])
        .collect::<Vec<u32>>();
    if variant == 7 {
        expected[0] = base;
    }
    let mut bytes = expected
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect::<Vec<_>>();
    if variant == 3 {
        bytes[4 * n as usize - 1] ^= 1;
    }
    if variant == 6 {
        bytes.pop();
    }
    let replace = I::Addiu {
        rt: R::T0,
        rs: R::ZERO,
        immediate: 0,
    };
    let mut ops = vec![
        I::Sltiu {
            rs: R::A0,
            rt: if variant == 8 { R::A0 } else { R::T0 },
            immediate: n as i16,
        },
        I::Beq {
            rs: R::T0,
            rt: R::ZERO,
            target: 0x200,
        },
        I::Sll {
            rd: R::T0,
            rt: R::A0,
            shift: if variant == 1 { 1 } else { 2 },
        },
        I::Lui {
            rt: R::T1,
            immediate: 0,
        },
        I::Addu {
            rd: R::T1,
            rs: R::T1,
            rt: R::T0,
        },
        I::Lw {
            rt: R::T0,
            base: R::T1,
            offset: if variant == 2 { 0x404 } else { base as i16 },
        },
        if variant == 5 {
            replace.clone()
        } else {
            I::nop()
        },
        I::Jr { rs: R::T0 },
        if variant == 11 { replace } else { I::nop() },
    ];
    if variant == 4 {
        ops.remove(6);
    }
    let code = ops
        .into_iter()
        .enumerate()
        .map(|(i, op)| (4 * i as u32, op))
        .collect::<Vec<_>>();
    match verify_psx(&code, base, &bytes, &expected, 0x200) {
        Ok(p) => {
            assert_eq!((p.selector(), p.jump(), p.fallback()), (R::A0, 28, 0x200));
            assert_eq!(p.cases(), expected);
            let mut out = vec![1];
            out.extend(
                (0..n + 2)
                    .chain([0x8000_0000, u32::MAX])
                    .map(|i| p.destination(i)),
            );
            out
        }
        Err(Error::Path(i)) => vec![2, i],
        Err(Error::Destination { index, target }) => {
            assert_eq!(
                target.to_le_bytes(),
                bytes[4 * index as usize..4 * index as usize + 4]
            );
            vec![3, index]
        }
        Err(Error::Instruction(20)) => vec![4],
        Err(Error::Placement) => vec![5],
        Err(Error::Guard) => vec![6],
        err => panic!("unexpected PSX outcome {n} {variant}: {err:?}"),
    }
}

// Literal addresses 16, 20, 24. BT or BF skips the replacement at 10.
fn choice(key: u32, taken: bool, claim: bool, v: u32) -> Vec<u32> {
    use sh2::{Instruction as I, Register as R};
    let words = [
        0xd403,
        0x6542,
        0xd603,
        0x3650,
        if taken { 0x8900 } else { 0x8b00 },
        0xd403,
        0x442b,
        if v == 2 { 0xe000 } else { 0x0009 },
    ];
    let code = words
        .into_iter()
        .enumerate()
        .map(|(i, w)| (2 * i as u32, sh2::decode_word(w).unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(code[6].1, I::Jmp { rm: R::R4 });
    let probe = if v == 3 { 0x1002u32 } else { 0x1000 };
    let literals = [
        (16, probe.to_be_bytes()),
        (20, key.to_be_bytes()),
        (24, 0x1800u32.to_be_bytes()),
    ];
    let want = Sh2LongwordChoice {
        probe,
        key: if v == 1 { key ^ 1 } else { key },
        equal: if claim { 0x1000 } else { 0x1800 },
        different: if claim { 0x1800 } else { 0x1000 },
    };
    match want.verify(&code, &literals) {
        Ok(()) => vec![1, want.equal, want.different],
        Err(Sh2ChoiceError::Mapping { expected, actual }) => {
            assert_eq!(want, expected);
            assert_eq!((actual.key, actual.probe), (key, probe));
            vec![0, actual.equal, actual.different]
        }
        Err(Sh2ChoiceError::Sequence) => vec![2],
        Err(Sh2ChoiceError::Placement) => vec![3],
        Err(e) => panic!("unexpected SH-2 error {e:?}"),
    }
}

// LSL.W #s,D2 / MOVEA.L #base,A1 / MOVEA.L d8(A1,D2.W),A0.
fn indexed(table: u32, entries: u32, shift: u32, disp: u8) -> Vec<u32> {
    use m68000::{
        AddressRegister::{A0, A1},
        CodeLocation,
        DataRegister::D2,
    };
    let info = M68000WordTable {
        index: D2,
        base: A1,
        destination: A0,
        table,
        entries,
    };
    let base = table.checked_add_signed(-i32::from(disp as i8)).unwrap();
    let mut bytes = vec![0xe1 | (((shift as u8) & 7) << 1), 0x4a, 0x22, 0x7c];
    bytes.extend(base.to_be_bytes());
    bytes.extend([0x20, 0x71, 0x20, disp]);
    let code = m68000::verify_placed_program(&bytes, CodeLocation::new(0x1000))
        .unwrap()
        .into_iter()
        .map(|s| (s.location, s.instruction))
        .collect::<Vec<_>>();
    match info.verify(&code) {
        Ok(()) => vec![1],
        Err(M68000TableError::Layout {
            table: t,
            entries: n,
        }) if (t, n) == (table, entries) => vec![0],
        Err(M68000TableError::Slot {
            id,
            pc,
            expected,
            actual,
        }) => {
            assert_eq!(pc, 0x1008);
            assert_eq!(expected, table + 4 * id);
            assert_ne!(actual, expected);
            vec![2, id]
        }
        err => panic!("unexpected MC68000 result {info:?}, shift {shift}: {err:?}"),
    }
}

fn byte_routes(rows: &mut Rows) {
    use z80::{ByteRegister::A, Flag, Location::ByteRegister};
    for k in [0, 1, 127, 128, 254, 255] {
        for (cc, jr) in [0x38, 0x30, 0x28, 0x20].into_iter().enumerate() {
            // CP k / JR cc / LD A on each arm / LD (HL),A / LD A,$11 / JP $6000.
            let bytes = [
                0xfe, k, jr, 4, 0x3e, 0x55, 0x18, 2, 0x3e, 0xaa, 0x77, 0x3e, 0x11, 0xc3, 0, 0x60,
            ];
            let proof = Z80ByteRoutes::from_bytes(0x4000, &bytes).unwrap();
            if k == 128 {
                assert!(matches!(
                    proof.prove(&[]),
                    Err(Z80RouteError::Condition(0x4002))
                ));
            }
            for x in 0..=255u8 {
                let out = proof.prove(&[(ByteRegister(A), x)]).unwrap();
                rows.check(
                    "byte-route",
                    &[k.into(), cc as u32, x.into()],
                    [
                        out.stored.unwrap().into(),
                        out.byte(A).unwrap().into(),
                        out.destination.into(),
                        u32::from(out.flag(Flag::Carry).unwrap()),
                        u32::from(out.flag(Flag::Zero).unwrap()),
                    ],
                );
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for n in [1, 2, 3, 5, 8, 16, 33] {
        for v in 0..12 {
            rows.check("jump-table", &[n, v], lookup(n, v));
        }
    }
    for k in [0, 1, 0x12345678, 0x80000000, u32::MAX] {
        for bt in [false, true] {
            for claim in [false, true] {
                for v in 0..4 {
                    rows.check(
                        "long-choice",
                        &[k, u32::from(bt), u32::from(claim), v],
                        choice(k, bt, claim, v),
                    );
                }
            }
        }
    }
    for table in [0x2000, 0x2001, 0xfffff8, 0xfffffc, 0x1000000, 0xfffffffc] {
        for n in [0, 1, 2, 5, 33, 8193] {
            for shift in [1, 2, 3, 8] {
                let ds: &[u8] = if table == 0x2000 {
                    &[0, 126, 128, 254]
                } else {
                    &[0]
                };
                for &d in ds {
                    rows.check(
                        "word-index",
                        &[table, n, shift, d.into()],
                        indexed(table, n, shift, d),
                    );
                }
            }
        }
    }
    rows.check(
        "word-index",
        &[0x2000, 8192, 2, 0],
        indexed(0x2000, 8192, 2, 0),
    );
    byte_routes(rows);
}
