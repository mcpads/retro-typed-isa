//! Hudson HuC6280 Hardware Manual §§2.1–2.2, block-transfer table
//! and MPR selection. The stack push order is also documented in
//! <https://github.com/pce-devel/huc/wiki/HuC6280-Instruction-Set#tii---transfer-increment-increment>.
use huc6280::{
    AnalysisPoint, HuC6280, Instruction,
    Location::{MemoryPageRegister as Mpr, Register},
    RegisterLocation::{Accumulator as A, StackPointer as S, X, Y},
    TState, decode_bytes,
};
use program_analysis::{
    ByteSpan,
    alignment::Error,
    memory::{
        Image, ImageError, ImagePart, PageImageError as E, PagedAnalysis, Policy, Reason,
        StorageTarget, Violation, huc6280::PageMap,
    },
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
};

fn span(start: u32, len: u32) -> ByteSpan {
    ByteSpan::new(start, len).unwrap()
}

fn at(pc: u16) -> AnalysisPoint {
    AnalysisPoint::new(pc, TState::Clear)
}

fn all() -> Policy<'static> {
    Policy {
        readable: &[ByteSpan::ALL],
        writable: &[ByteSpan::ALL],
        protected: &[],
    }
}

fn code(origin: u16, bytes: &[u8]) -> Vec<(u16, Instruction)> {
    let mut pos = 0;
    let mut result = Vec::new();
    while pos < bytes.len() {
        let ins = decode_bytes(&bytes[pos..]).unwrap();
        result.push((origin + pos as u16, ins));
        pos += ins.encoded_len();
    }
    result
}

fn pages() -> PageMap {
    PageMap::new([
        None,
        Some(9),
        Some(3),
        Some(4),
        Some(5),
        Some(7),
        None,
        Some(7),
    ])
}

#[test]
fn tam_changes_the_final_write_and_the_complete_save_and_pull_sequence_remains_visible() {
    let mut input = code(
        0xe100,
        &[
            0xa9, 6, 0x53, 0x20, // LDA #6 / TAM #$20
            0x73, 0xff, 0x5f, 0xff, 0x9f, 3, 0, // TII $5fff,$9fff,3
            0xea,
        ],
    );
    input.reverse();
    let logical = Policy {
        protected: &[span(0xe001, 1)],
        ..all()
    };
    let mut verify = |bank| {
        input[3].1 = decode_bytes(&[0xa9, bank]).unwrap();
        Image::<HuC6280>::new(&input).prepare()?.verify_pages(
            at(0xe100),
            &[(S, 0xff)],
            pages(),
            &logical,
            &all(),
        )
    };
    let result = verify(6).unwrap();
    let expected = [
        (Write, 0x21ff, 0x121ff),
        (Write, 0x21fe, 0x121fe),
        (Write, 0x21fd, 0x121fd),
        (Read, 0x5fff, 0x7fff),
        (Write, 0x9fff, 0xbfff),
        (Read, 0x6000, 0x8000),
        (Write, 0xa000, 0xc000),
        (Read, 0x6001, 0x8001),
        (Write, 0xa001, 0xc001),
        (Read, 0x21fd, 0x121fd),
        (Read, 0x21fe, 0x121fe),
        (Read, 0x21ff, 0x121ff),
    ];
    let data = result.accesses(2).unwrap();
    assert_eq!(data.len(), expected.len());
    for (i, (kind, cpu, bus)) in expected.into_iter().enumerate() {
        assert_eq!(
            (data[i].operand, data[i].kind, data[i].occurrence),
            (i, kind, Always)
        );
        assert_eq!((data[i].logical, data[i].bus), (span(cpu, 1), span(bus, 1)));
    }
    let ordinary = result.ordinary();
    for register in [A, X, Y] {
        assert_eq!(ordinary.values_before(3, &Register(register)), None);
    }
    assert_eq!(
        ordinary.before(3, &Register(S)).unwrap().constant,
        Some(0xff)
    );
    assert_eq!(ordinary.before(3, &Mpr(5)).unwrap().constant, Some(6));
    assert!(matches!(
        verify(7),
        Err(E::Alias {
            input: 1,
            operand: 8,
            address: 0xa001,
            bus: 0xe001,
            alias: 0xe001,
            target: StorageTarget::Protected(0)
        })
    ));
}

const TRANSFER: [u8; 7] = [0x73, 0xff, 0x5f, 0xff, 0x9f, 3, 0];

#[test]
fn page_crossings_depend_on_each_pointer_motion() {
    // $5fff and $9fff are the last bytes of their pages. Incrementing
    // crosses the boundary, alternating returns to it on the third byte.
    for (opcode, expected) in [
        (0x73, [0x7fff, 0xbfff, 0x8000, 0xe000, 0x8001, 0xe001]), // TII
        (0xc3, [0x7fff, 0xbfff, 0x7ffe, 0xbffe, 0x7ffd, 0xbffd]), // TDD
        (0xd3, [0x7fff, 0xbfff, 0x8000, 0xbfff, 0x8001, 0xbfff]), // TIN
        (0xe3, [0x7fff, 0xbfff, 0x8000, 0xe000, 0x8001, 0xbfff]), // TIA
        (0xf3, [0x7fff, 0xbfff, 0x8000, 0xe000, 0x7fff, 0xe001]), // TAI
    ] {
        let mut bytes = TRANSFER;
        bytes[0] = opcode;
        let input = code(0xe100, &bytes);
        let image = Image::<HuC6280>::new(&input).prepare().unwrap();
        let report = image
            .verify_pages(at(0xe100), &[(S, 0)], pages(), &all(), &all())
            .unwrap();
        let events = report.accesses(0).unwrap();
        assert_eq!(events.len(), 12);
        for (event, address) in events[3..9].iter().zip(expected) {
            assert_eq!(event.bus, span(address, 1), "opcode {opcode:#x}");
        }
    }
}

#[test]
fn stack_payload_and_last_pull_need_both_permissions() {
    let input = code(0xe100, &TRANSFER);
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    // At S=0 the second and third saves wrap to $21ff and $21fe.
    let check = |logical: &Policy<'_>, bus: &Policy<'_>| {
        image.check_pages(at(0xe100), &[(S, 0)], pages(), logical, bus)
    };
    for (kind, operand, cpu, bus) in [
        (Write, 2, 0x21fe, 0x121fe),
        (Read, 7, 0x6001, 0x8001),
        (Write, 8, 0xa001, 0xe001),
        (Read, 11, 0x2100, 0x12100),
    ] {
        let except = |byte| [span(0, byte), span(byte + 1, 0x200000 - byte - 1)];
        let deny = |regions| match kind {
            Read => Policy {
                readable: regions,
                ..all()
            },
            Write => Policy {
                writable: regions,
                ..all()
            },
        };
        let cpu_ranges = except(cpu);
        let bus_ranges = except(bus);
        assert!(matches!(
            check(&deny(&cpu_ranges), &all()),
            Err(E::Image(ImageError::Memory(Violation::Operand {
                input: 0, operand: i, kind: k, reason: Reason::Outside { bytes }
            }))) if (i, k, bytes) == (operand, kind, span(cpu, 1))
        ));
        assert!(matches!(
            check(&all(), &deny(&bus_ranges)),
            Err(E::Bus {
                input: 0, operand: i, kind: k, logical, address, reason: Reason::Outside { bytes }
            }) if (i, k, logical, address, bytes) == (operand, kind, cpu, bus, span(bus, 1))
        ));
    }
}

#[test]
fn incomplete_stack_or_page_facts_are_rejected_at_first_use() {
    let input = code(0xe100, &TRANSFER);
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    assert!(matches!(
        image.check_pages(at(0xe100), &[], pages(), &all(), &all()),
        Err(E::Image(ImageError::Memory(Violation::Operand {
            input: 0,
            operand: 0,
            kind: Write,
            reason: Reason::Address(Error::Unresolved)
        })))
    ));
    for (page, event, address) in [(1, 0, 0x2100), (3, 5, 0x6000), (5, 6, 0xa000)] {
        let mut banks = pages().registers();
        banks[page] = None;
        assert!(matches!(
            image.check_pages(at(0xe100), &[(S, 0)], PageMap::new(banks), &all(), &all()),
            Err(E::Missing { input: 0, operand, logical }) if (operand, logical) == (event, address)
        ));
    }
}

#[test]
fn remapping_the_last_byte_of_the_instruction_invalidates_its_fetch() {
    // The TII opcode and first five operand bytes are on page 4.
    let input = code(0x9ff6, &[&[0xa9, 6, 0x53, 0x20][..], &TRANSFER].concat());
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    assert!(matches!(
        image.check_pages(at(0x9ff6), &[(S, 0)], pages(), &all(), &all()),
        Err(E::Fetch {
            input: 2,
            address: 0xa000,
            expected: 0xe000,
            actual: Some(0xc000)
        })
    ));
}

#[test]
fn stack_saves_and_payload_writes_cannot_overwrite_instruction_bytes() {
    let input = code(0xe100, &TRANSFER);
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let mut banks = pages().registers();
    banks[1] = Some(7); // Stack byte $2100 now shares storage with the TII opcode.
    assert!(matches!(
        image.check_pages(at(0xe100), &[(S, 0)], PageMap::new(banks), &all(), &all()),
        Err(E::Alias {
            input: 0,
            operand: 0,
            address: 0x2100,
            bus: 0xe100,
            alias: 0xe100,
            target: StorageTarget::Image(ImagePart::Instruction(0))
        })
    ));
    // Direct image conflict with the very last payload byte.
    let input = code(0xa001, &TRANSFER);
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    assert!(matches!(
        image.check_pages(at(0xa001), &[(S, 0)], pages(), &all(), &all()),
        Err(E::Image(ImageError::Write {
            input: 0,
            operand: 8,
            part: ImagePart::Instruction(0),
            address: 0xa001
        }))
    ));
}

#[test]
fn joins_cross_stack_and_bank_alternatives_only_for_the_six_temporary_accesses() {
    let prefix = [
        0xd0, 9, // BNE second
        0xa2, 0, 0x9a, 0xa9, 6, 0x53, 0x22, // S=0, MPR1=MPR5=6
        0x80, 7, // BRA transfer
        0xa2, 0xff, 0x9a, 0xa9, 8, 0x53, 0x22, // S=$ff, MPR1=MPR5=8
    ];
    let mut bytes = prefix.to_vec();
    bytes.extend(TRANSFER);
    bytes.push(0xea);
    let input = code(0xe100, &bytes);
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let result = image
        .verify_pages(at(0xe100), &[], pages(), &all(), &all())
        .unwrap();
    let graph = result.ordinary().graph();
    let index = (0..input.len())
        .find(|&i| graph.input_index(i) == Some(10))
        .unwrap();
    let events = result.accesses(index).unwrap();
    assert_eq!(events.len(), 6 * 4 + 6 + 2);
    let addresses = |i| {
        events
            .iter()
            .filter(|e| e.operand == i)
            .map(|e| e.bus.first())
            .collect::<Vec<_>>()
    };
    assert_eq!(addresses(0), [0xc100, 0x10100, 0xc1ff, 0x101ff]);
    assert_eq!(addresses(2), [0xc1fe, 0x101fe, 0xc1fd, 0x101fd]);
    assert_eq!(addresses(8), [0xc001, 0x10001]);
    assert_eq!(addresses(9), addresses(2));
    assert_eq!(addresses(11), addresses(0));

    // Only the uncorrelated pair ($ff,6) can hit this third save.
    let bus = Policy {
        protected: &[span(0xc1fd, 1)],
        ..all()
    };
    assert!(matches!(
        image.check_pages(at(0xe100), &[], pages(), &all(), &bus),
        Err(E::Bus {
            input: 10,
            operand: 2,
            logical: 0x21fd,
            address: 0xc1fd,
            kind: Write,
            ..
        })
    ));
}

#[test]
fn clobbered_stack_values_cannot_be_used_to_justify_a_following_tam() {
    let input = code(
        0xe100,
        &[
            0x73, 0x00, 0x40, 0xfd, 0x21, 3, 0, // TII $4000,$21fd,3 writes all saves
            0x53, 0x20, // TAM #$20
            0xea,
        ],
    );
    let initial = [(A, 6), (X, 1), (Y, 2), (S, 0xff)];
    let result = Image::<HuC6280>::new(&input)
        .prepare()
        .unwrap()
        .check_pages(at(0xe100), &initial, pages(), &all(), &all())
        .unwrap();
    for register in [A, X, Y] {
        assert_eq!(result.values_before(1, &Register(register)), None);
    }
    assert_eq!(result.values_before(2, &Mpr(5)), None);
    assert_eq!(result.before(2, &Register(S)).unwrap().constant, Some(0xff));
}

#[test]
fn zero_length_includes_the_final_wrapped_source_byte() {
    let input = code(0xe100, &[0xd3, 0, 0x80, 0, 0x40, 0, 0]); // TIN $8000,$4000,0
    let map = PageMap::new([0, 1, 2, 3, 4, 5, 6, 7].map(Some));
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let bus = Policy {
        readable: &[span(0, 0x7fff), span(0x8000, 0x8000)],
        ..all()
    };
    assert!(matches!(
        image.check_pages(at(0xe100), &[(S, 0)], map, &all(), &bus),
        Err(E::Bus {
            input: 0,
            operand: 131_073,
            logical: 0x7fff,
            address: 0x7fff,
            kind: Read,
            ..
        })
    ));
}

#[test]
fn only_retained_transfer_events_are_limited() {
    assert_eq!(PagedAnalysis::MAX_TRANSFER_ACCESSES, 4 * (2 * 65_536 + 6));
    let bytes = [0xd3, 0, 0x80, 0, 0x40, 0, 0].repeat(5);
    let input = code(0xe100, &bytes);
    let map = PageMap::new([0, 1, 2, 3, 4, 5, 6, 7].map(Some));
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    assert!(matches!(
        image.verify_pages(at(0xe100), &[(S, 0)], map, &all(), &all()),
        Err(E::TransferLimit { input: 4 })
    ));
    let result = image
        .check_pages(at(0xe100), &[(S, 0)], map, &all(), &all())
        .unwrap();
    assert_eq!(result.graph().facts().instructions().len(), 5);
}
