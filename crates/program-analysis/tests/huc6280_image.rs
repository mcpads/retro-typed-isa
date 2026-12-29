//! Hudson HuC6280 hardware manual §2.2. A13–A20 are driven from the
//! register for the logical page of each byte, including instruction bytes.
use huc6280::{
    AnalysisPoint, HuC6280, Instruction,
    RegisterLocation::{Accumulator as A, X},
    TState, decode_bytes,
};
use program_analysis::{
    AnalysisError, ByteSpan,
    memory::{
        Image, ImageError, ImagePart, ImageRegion, PageImageError as E, Policy, Reason,
        StorageError, StorageTarget, Violation, huc6280::PageMap,
    },
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
};

fn code(base: u16, bytes: &[u8]) -> Vec<(u16, Instruction)> {
    let mut result = vec![];
    let mut i = 0;
    while i < bytes.len() {
        let op = decode_bytes(&bytes[i..]).unwrap();
        result.push((base + i as u16, op));
        i += op.encoded_len();
    }
    result
}

fn at(pc: u16) -> AnalysisPoint {
    AnalysisPoint::new(pc, TState::Clear)
}

fn span(start: u32, len: u32) -> ByteSpan {
    ByteSpan::new(start, len).unwrap()
}

fn map(page2: Option<u8>) -> PageMap {
    PageMap::new([
        None,
        Some(0xf8),
        page2,
        Some(3),
        Some(7),
        Some(0x15),
        None,
        None,
    ])
}

#[test]
fn pointer_permission_is_whole_in_cpu_space_and_split_across_bus_pages() {
    // JMP ($5fff). $5fff is the last byte of bank $ff, $6000 starts bank 3.
    let input = code(0x8000, &[0x6c, 0xff, 0x5f]);
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let logical = Policy {
        readable: &[span(0x5fff, 2)],
        ..Default::default()
    };
    let bus = Policy {
        readable: &[span(0x1fffff, 1), span(0x6000, 1)],
        ..Default::default()
    };
    let check = |logical: &Policy<'_>, bus: &Policy<'_>| {
        image.verify_pages(at(0x8000), &[], map(Some(0xff)), logical, bus)
    };
    let result = check(&logical, &bus).unwrap();
    let data = result.accesses(0).unwrap();
    assert_eq!(data.len(), 2);
    for (i, a) in data.iter().enumerate() {
        assert_eq!((a.operand, a.kind, a.occurrence), (0, Read, Always));
        assert_eq!(a.logical, span(0x5fff + i as u32, 1));
        assert_eq!(a.bus, bus.readable[i]);
    }
    assert_eq!(result.accesses(1), None);
    assert!(matches!(
        check(
            &Policy {
                readable: &[span(0x5fff, 1), span(0x6000, 1)],
                ..logical
            },
            &bus
        ),
        Err(E::Image(ImageError::Memory(Violation::Operand {
            operand: 0,
            reason: Reason::Outside { .. },
            ..
        })))
    ));
    assert!(matches!(
        check(
            &logical,
            &Policy {
                readable: &bus.readable[..1],
                ..bus
            }
        ),
        Err(E::Bus {
            input: 0,
            operand: 0,
            logical: 0x6000,
            address: 0x6000,
            kind: Read,
            reason: Reason::Outside { .. }
        })
    ));
}

#[test]
fn a_revisited_instruction_must_still_be_the_supplied_instruction() {
    // TAM #$10 / BNE $9ffe. The branch itself is fetched on page five.
    let input = code(0x9ffe, &[0x53, 0x10, 0xd0, 0xfc]);
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let check = |regs: &[_]| {
        image.verify_pages(
            at(0x9ffe),
            regs,
            map(None),
            &Policy::default(),
            &Policy::default(),
        )
    };
    assert_eq!(check(&[(A, 7)]).unwrap().accesses(0), Some(&[][..]));
    assert!(matches!(
        check(&[(A, 9)]),
        Err(E::Fetch {
            input: 0,
            address: 0x9ffe,
            expected: 0xfffe,
            actual: Some(0x13ffe)
        })
    ));
    assert!(matches!(
        check(&[]),
        Err(E::Fetch {
            input: 0,
            address: 0x9ffe,
            expected: 0xfffe,
            actual: None
        })
    ));
    assert!(matches!(
        check(&[(A, 7), (A, 7)]),
        Err(E::Image(ImageError::Analysis(AnalysisError::Input(1))))
    ));
}

#[test]
fn a_tam_in_the_inventory_forbids_a_fixed_map_but_only_executed_fetches_must_agree() {
    // BRA over an unreachable TAM. The code declaration still needs backing.
    let mut input = code(0x8000, &[0x80, 2, 0x53, 0x10, 0xea]);
    input.push((0xc000, decode_bytes(&[0xea]).unwrap()));
    let policy = Policy::default();
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    assert!(matches!(
        image.map_storage(&map(None).windows(0), &policy),
        Err(StorageError::MappingChange(1))
    ));
    assert!(matches!(
        image.verify_pages(at(0x8000), &[], map(None), &policy, &policy),
        Err(E::Storage(StorageError::Unmapped(0xc000)))
    ));
    let mut banks = map(None).registers();
    banks[6] = Some(7);
    assert!(matches!(
        image.verify_pages(at(0x8000), &[], PageMap::new(banks), &policy, &policy),
        Err(E::Storage(StorageError::Overlap { .. }))
    ));
    banks[6] = Some(8);
    image
        .verify_pages(at(0x8000), &[], PageMap::new(banks), &policy, &policy)
        .unwrap();
    let noop = code(0x8000, &[0x53, 0, 0xea]);
    let prepared = Image::<HuC6280>::new(&noop).prepare().unwrap();
    prepared
        .map_storage(&map(None).windows(0), &policy)
        .unwrap();
}

#[test]
fn reassigning_the_protected_page_cannot_move_its_exception_to_an_alias() {
    // TAM #$0c changes pages 2 and 3. STA $4000,X hits the old exception
    // at $6001 when the accumulator names the entry bank of page three.
    let input = code(0x8000, &[0x53, 0x0c, 0x9d, 0, 0x40]);
    let exceptions = [span(0x6001, 1)];
    let regions = [ImageRegion {
        bytes: span(0x6000, 4),
        exceptions: &exceptions,
    }];
    let image = Image::<HuC6280>::new(&input)
        .with_regions(&regions)
        .prepare()
        .unwrap();
    let logical = Policy {
        writable: &[span(0x4000, 4)],
        ..Default::default()
    };
    let bus = Policy {
        writable: &[span(0, 1 << 21)],
        ..Default::default()
    };
    let check =
        |bank| image.verify_pages(at(0x8000), &[(A, bank), (X, 1)], map(None), &logical, &bus);
    assert!(matches!(
        check(3),
        Err(E::Alias {
            input: 1,
            operand: 0,
            address: 0x4001,
            bus: 0x6001,
            alias: 0x6001,
            target: StorageTarget::Image(ImagePart::Region(0))
        })
    ));
    assert_eq!(
        check(8).unwrap().accesses(1).unwrap()[0].bus,
        span(0x10001, 1)
    );
    let bad = Policy {
        protected: &[span(0x10001, 1)],
        ..bus
    };
    assert!(matches!(
        image.verify_pages(at(0x8000), &[(A, 8), (X, 1)], map(None), &logical, &bad),
        Err(E::Bus {
            kind: Write,
            reason: Reason::Protected {
                address: 0x10001,
                ..
            },
            ..
        })
    ));
}

#[test]
fn a_missing_data_page_can_be_populated_before_use_but_cannot_be_guessed() {
    // TMA #2 / TAM #4 / LDA $4001. MPR1 is the source for MPR2.
    let input = code(0x8000, &[0x43, 2, 0x53, 4, 0xad, 1, 0x40]);
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let logical = Policy {
        readable: &[span(0x4001, 1)],
        ..Default::default()
    };
    let bus = Policy {
        readable: &[span(0x1f0001, 1)],
        ..Default::default()
    };
    image
        .verify_pages(at(0x8000), &[], map(None), &logical, &bus)
        .unwrap();
    let mut banks = map(Some(0xf8)).registers();
    banks[1] = None;
    assert!(matches!(
        image.verify_pages(at(0x8000), &[], PageMap::new(banks), &logical, &bus),
        Err(E::Missing {
            input: 2,
            operand: 0,
            logical: 0x4001
        })
    ));
}
