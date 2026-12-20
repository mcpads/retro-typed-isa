//! IDT R30xx manual, memory opcodes. PSX-SPX, unaligned transfer byte
//! tables. The expected lane lengths here do not call MemoryLocation::resolve.
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::{Access, Error, verify_psx},
};
use psx_r3000a::{Instruction as I, Location::Gpr, PsxR3000A as Cpu, Register as R, decode_word};
use typed_isa_core::AccessKind::{Read, Write};

#[test]
fn integer_and_cop2_operands_require_their_own_alignment() {
    for (op, kind, width) in [
        (0x20, Read, 1),
        (0x24, Read, 1),
        (0x28, Write, 1),
        (0x21, Read, 2),
        (0x25, Read, 2),
        (0x29, Write, 2),
        (0x23, Read, 4),
        (0x2b, Write, 4),
        (0x32, Read, 4),
        (0x3a, Write, 4),
    ] {
        let ins = decode_word((op << 26) | (4 << 21) | (8 << 16) | 0xfffc, 0).unwrap();
        assert_eq!(verify_psx(&ins, 0, |_| None), Err(Error::Unresolved));
        for lane in 0..4 {
            let address = 0x1000 + lane;
            let expected = if address % width == 0 {
                Ok(Access {
                    kind,
                    bytes: ByteSpan::new(address, width).unwrap(),
                })
            } else {
                Err(Error::Misaligned {
                    address,
                    alignment: width,
                })
            };
            assert_eq!(
                verify_psx(&ins, 0, |r| (r == R::A0).then_some(address + 4)),
                expected
            );
            let a = RegisterAnalysis::<Cpu>::analyze_with_inputs(
                &[(0, ins.clone())],
                0,
                &[Gpr(R::A0)],
                &[(Gpr(R::A0), address + 4)],
            )
            .unwrap();
            let items = a.memory_operands(0).unwrap();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].source.kind, kind);
            assert_eq!(items[0].bytes, expected.map(|access| access.bytes));
        }
    }
}

#[test]
fn merge_transfers_include_only_the_specified_lanes() {
    for (op, kind, expected) in [
        (0x22, Read, [(0, 1), (0, 2), (0, 3), (0, 4)]),
        (0x26, Read, [(0, 4), (1, 3), (2, 2), (3, 1)]),
        (0x2a, Write, [(0, 1), (0, 2), (0, 3), (0, 4)]),
        (0x2e, Write, [(0, 4), (1, 3), (2, 2), (3, 1)]),
    ] {
        for (lane, (start, len)) in expected.into_iter().enumerate() {
            let ins = decode_word((op << 26) | (8 << 16) | 0xfffc | lane as u32, 0).unwrap();
            let span = ByteSpan::new(0xffff_fffc + start, len).unwrap();
            assert_eq!(
                verify_psx(&ins, 0, |_| panic!("zero is architectural")),
                Ok(Access { kind, bytes: span })
            );
            let a = RegisterAnalysis::<Cpu>::analyze(&[(0, ins)], 0, &[]).unwrap();
            assert_eq!(a.memory_operands(0).unwrap()[0].bytes, Ok(span));
        }
    }
    assert_eq!(verify_psx(&I::nop(), 0, |_| None), Err(Error::NoMemory));
    assert_eq!(verify_psx(&I::nop(), 1, |_| None), Err(Error::Instruction));
}

#[test]
fn a_delayed_base_still_names_the_old_address_for_one_instruction() {
    let base = Gpr(R::A0);
    let store = I::Sb {
        rt: R::T0,
        base: R::A0,
        offset: 1,
    };
    let a = RegisterAnalysis::<Cpu>::analyze(
        &[
            (
                0,
                I::Addiu {
                    rt: R::A0,
                    rs: R::ZERO,
                    immediate: 8,
                },
            ),
            (
                4,
                I::Lw {
                    rt: R::A0,
                    base: R::A1,
                    offset: 0,
                },
            ),
            (8, store.clone()),
            (12, store),
        ],
        0,
        &[base],
    )
    .unwrap();
    assert_eq!(
        a.memory_operands(2).unwrap()[0].bytes,
        Ok(ByteSpan::new(9, 1).unwrap())
    );
    assert_eq!(
        a.memory_operands(3).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
}
