//! WDC W65C816S §§2.7, 3.5, 7.20 and Table 5-7. The selector groups here
//! are from Table 5-4, independent of the production address-mode lookup.
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    ControlAction, ControlBoundary, ReferenceKind, StaticSemantics, StorageRelation,
};
use w65c816::{
    AccumulatorView::{Full, Low},
    CodeLocation, CpuMode, InstructionSemantics, Location, Reference,
    RegisterLocation::{self as Reg, *},
    W65C816M16X16,
    Width::{Eight, Sixteen},
    decode_bytes, semantics_at,
};

const MODES: [CpuMode; 5] = [
    CpuMode::Emulation,
    CpuMode::NATIVE_M8_X8,
    CpuMode::NATIVE_M16_X8,
    CpuMode::NATIVE_M8_X16,
    CpuMode::NATIVE_M16_X16,
];

fn facts(mode: CpuMode, bytes: &[u8]) -> InstructionSemantics {
    let ins = decode_bytes(bytes, mode.widths()).unwrap().instruction;
    semantics_at(&ins, CodeLocation::new(0x83, 0x8000), mode).unwrap()
}

fn register(f: &InstructionSemantics, reg: Reg, kind: AccessKind) -> bool {
    f.location_accesses
        .iter()
        .any(|a| a.location == Location::Register(reg) && a.kind == kind)
}

fn references(f: &InstructionSemantics) -> Vec<(u32, u8)> {
    f.static_references
        .iter()
        .map(|r| {
            let Reference::Data { address, byte_len } = r.target else {
                panic!()
            };
            assert_eq!(r.kind, ReferenceKind::Read);
            (address, byte_len)
        })
        .collect()
}

#[test]
fn pointer_bank_and_operand_bank_have_distinct_dependencies() {
    for mode in MODES {
        // ORA/AND/EOR/ADC/STA/LDA/CMP/SBC.
        for base in (0u8..=0xe0).step_by(0x20) {
            for low in [
                0x01, 0x11, 0x12, 0x13, 0x03, 0x07, 0x17, 0x0f, 0x1f, 0x05, 0x0d,
            ] {
                let f = facts(mode, &[base | low, 0x41, 0x55, 0x80]);
                assert_eq!(
                    register(&f, DataBank, Read),
                    matches!(low, 1 | 0x11 | 0x12 | 0x13 | 0x0d),
                    "{mode:?} {:02x}",
                    base | low
                );
                assert_eq!(
                    register(&f, DirectPage, Read),
                    matches!(low, 1 | 5 | 7 | 0x11 | 0x12 | 0x17)
                );
                assert_eq!(register(&f, StackPointer, Read), matches!(low, 3 | 0x13));
            }
        }
        let pei = facts(mode, &[0xd4, 0x80]);
        assert!(register(&pei, DirectPage, Read));
        assert!(!register(&pei, DataBank, Read));
        for op in [0x7c, 0xfc] {
            let indexed = facts(mode, &[op, 0xff, 0x31]);
            assert!(register(&indexed, ProgramBank, Read));
            assert!(register(&indexed, X(mode.widths().index), Read));
            assert!(indexed.static_references.is_empty());
        }
        for (op, len) in [(0x6c, 2), (0xdc, 3)] {
            let plain = facts(mode, &[op, 0xff, 0x31]);
            assert!(!register(&plain, ProgramBank, Read));
            assert_eq!(references(&plain), [(0x31ff, len)]);
            let edge = facts(mode, &[op, 0xff, 0xff]);
            assert!(edge.static_references.is_empty());
            assert!(edge.location_accesses.iter().any(|a| matches!(&a.location,
                Location::Memory(m) if m.byte_len()==len)));
        }
    }
}

#[test]
fn native_interrupts_and_long_calls_save_the_program_bank() {
    for mode in MODES {
        let emulation = mode == CpuMode::Emulation;
        assert!(register(
            &facts(mode, &[0x22, 0, 0, 0x80]),
            ProgramBank,
            Read
        ));
        assert!(!register(&facts(mode, &[0x20, 0, 0x80]), ProgramBank, Read));
        for (op, vector) in [
            (0, if emulation { 0xfffe } else { 0xffe6 }),
            (2, if emulation { 0xfff4 } else { 0xffe4 }),
        ] {
            let f = facts(mode, &[op, 0x55]);
            assert_eq!(register(&f, ProgramBank, Read), !emulation);
            assert_eq!(references(&f), [(vector, 2)]);
            let ControlAction::Boundary(ControlBoundary::Trap {
                resume: Some(resume),
                ..
            }) = f.control_flow.action
            else {
                panic!()
            };
            assert_eq!(
                resume.location(),
                CodeLocation::new(if emulation { 0 } else { 0x83 }, 0x8002)
            );
            assert_eq!(resume.mode(), Some(mode));
        }
    }
}

#[test]
fn transfers_depend_on_live_source_bytes_and_block_moves_use_index_width() {
    for mode in MODES {
        let w = mode.widths();
        for op in [0xaa, 0xa8] {
            let f = facts(mode, &[op]);
            assert_eq!(register(&f, Accumulator(Full), Read), w.index == Sixteen);
            assert_eq!(register(&f, Accumulator(Low), Read), w.index == Eight);
        }
        for (op, reg) in [(0x8a, X as fn(_) -> _), (0x98, Y)] {
            let f = facts(mode, &[op]);
            let wide = w.index == Sixteen && w.accumulator == Sixteen;
            assert_eq!(register(&f, reg(Sixteen), Read), wide);
            assert_eq!(register(&f, reg(Eight), Read), !wide);
        }
        for op in [0x44, 0x54] {
            let f = facts(mode, &[op, 0x7e, 0xff]);
            for kind in [Read, Write] {
                for reg in [X(w.index), Y(w.index), Accumulator(Full)] {
                    assert!(register(&f, reg, kind));
                }
            }
            assert!(register(&f, DataBank, Write));
        }
    }
}

#[test]
fn long_word_crossing_the_top_of_the_address_space_has_two_references() {
    let load = |addr: u32| {
        facts(
            CpuMode::NATIVE_M16_X16,
            &[0xaf, addr as u8, (addr >> 8) as u8, (addr >> 16) as u8],
        )
    };
    let memory = |f: InstructionSemantics| {
        f.location_accesses
            .into_iter()
            .find(|a| matches!(a.location, Location::Memory(_)))
            .unwrap()
            .location
    };
    assert_eq!(references(&load(0x00ffff)), [(0xffff, 2)]);
    assert_eq!(references(&load(0xffffff)), [(0xffffff, 1), (0, 1)]);
    let top = memory(load(0xffffff));
    let vector = memory(facts(CpuMode::NATIVE_M16_X16, &[0x6c, 0, 0]));
    for (other, expected) in [
        (memory(load(0)), StorageRelation::Overlapping),
        (memory(load(1)), StorageRelation::Disjoint),
        (vector, StorageRelation::Overlapping),
    ] {
        assert_eq!(W65C816M16X16::storage_relation(&top, &other), expected);
        assert_eq!(W65C816M16X16::storage_relation(&other, &top), expected);
    }
}
