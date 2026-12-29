//! The Hudson HuC6280 transfer opcodes are encoded directly here.
//! Lean supplies the event ordinals, address alternatives and permissions.
use super::Rows;
use huc6280::{
    AnalysisPoint, HuC6280, Instruction, RegisterLocation::StackPointer, TState, decode_bytes,
};
use program_analysis::{
    ByteSpan, alignment,
    memory::{
        Image, ImageError, ImagePart, PageImageError as Error, PagedAnalysis, Policy, Reason,
        StorageTarget, Violation, huc6280::PageMap,
    },
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence,
};

const PC: u16 = 0xe100;

fn program(op: u8, variant: u32) -> Vec<(u16, Instruction)> {
    let mut code = Vec::new();
    let mut pc = PC;
    let mut emit = |bytes: &[u8]| {
        let instruction = decode_bytes(bytes).unwrap();
        assert_eq!(instruction.encoded_len(), bytes.len());
        code.push((pc, instruction));
        pc += bytes.len() as u16;
    };
    match variant {
        2 | 3 | 15 => {
            // BNE to the second arm. In case 15, LDX and TXS also
            // change S, and both TAMs select MPR1 as well as MPR5.
            let stack = variant == 15;
            let mask = if stack { 0x22 } else { 0x20 };
            emit(&[0xd0, if stack { 9 } else { 6 }]);
            if stack {
                emit(&[0xa2, 0]);
                emit(&[0x9a]);
            }
            emit(&[0xa9, 6]);
            emit(&[0x53, mask]);
            emit(&[0x80, if stack { 7 } else { 4 }]);
            if stack {
                emit(&[0xa2, 0xff]);
                emit(&[0x9a]);
            }
            emit(&[0xa9, if variant == 2 { 7 } else { 8 }]);
            emit(&[0x53, mask]);
        }
        4 => {
            emit(&[0xea]);
            emit(&[0xea]);
            emit(&[0x53, 0x20]); // Unknown accumulator.
        }
        _ => {
            let bank = match variant {
                1 | 11 => 7,
                14 => 9,
                _ => 6,
            };
            emit(&[0xa9, bank]);
            emit(&[0x53, if variant == 16 { 0x22 } else { 0x20 }]);
        }
    }
    let (src, dst): (u16, u16) = match variant {
        9 => (0x6000, 0xa000),
        10 => (0xffff, 0xbfff),
        11 => (0x5fff, 0xa100),
        14 => (0x5fff, 0xa1ff),
        _ => (0x5fff, 0x9fff),
    };
    let [sl, sh] = src.to_le_bytes();
    let [dl, dh] = dst.to_le_bytes();
    emit(&[op, sl, sh, dl, dh, 3, 0]);
    if variant == 13 {
        emit(&[0x8d, 1, 0xa0]); // STA $a001
    }
    emit(&[0xea]);
    code.reverse(); // NOP is always input 0, independent of graph order.
    code
}

fn pages(variant: u32) -> PageMap {
    let mut map = [
        None,
        Some(9),
        Some(3),
        Some(4),
        Some(5),
        Some(7),
        None,
        Some(7),
    ];
    match variant {
        5 | 16 => map[1] = None,
        6 => map[3] = None,
        7 => map[5] = None,
        10 => {
            map[0] = Some(11);
            map[6] = Some(12);
        }
        12 => map[1] = Some(7),
        _ => {}
    }
    PageMap::new(map)
}

fn accesses(proof: &PagedAnalysis, variant: u32) -> Vec<[u32; 4]> {
    let graph = proof.ordinary().graph();
    let block = 1 + usize::from(variant == 13);
    let mut events = Vec::new();
    for i in 0..graph.facts().instructions().len() {
        let input = graph.input_index(i).unwrap();
        let ops = proof.accesses(i).unwrap();
        if variant == 13 && input == 1 {
            assert_eq!(ops.len(), 1);
            assert_eq!(ops[0].operand, 0);
            assert_eq!(ops[0].kind, Write);
            assert_eq!(ops[0].logical.first(), 0xa001);
        } else if input != block {
            assert!(ops.is_empty());
            continue;
        } else {
            // Check the published event, S, bank order before sorting
            // the comparison rows. A wrapped S is not in address order.
            assert!(
                ops.iter()
                    .map(|a| {
                        let s = match a.operand {
                            0..=2 => (a.logical.first() + a.operand as u32) as u8,
                            9..=11 => (a.logical.first() + 11 - a.operand as u32) as u8,
                            _ => 0, // The payload is independent of S.
                        };
                        (a.operand, s, a.bus.first())
                    })
                    .is_sorted()
            );
        }
        for a in ops {
            assert_eq!(a.occurrence, AccessOccurrence::Always);
            assert_eq!(a.logical.first(), a.logical.last());
            assert_eq!(a.bus.first(), a.bus.last());
            events.push([
                a.operand as u32,
                a.logical.first(),
                a.bus.first(),
                u32::from(a.kind == Write),
            ]);
        }
    }
    // Keep duplicates. Each save, payload byte and restore has its own
    // ordinal, even when multiple events visit the same physical byte.
    events.sort_unstable();
    events
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hole {
    Logical(AccessKind, u32),
    Bus(AccessKind, u32),
}

fn failure(error: Error, variant: u32, hole: Option<Hole>) -> u32 {
    match error {
        Error::Missing {
            input: 1,
            operand,
            logical,
        } => {
            assert!(matches!(
                (variant, operand, logical),
                (4, 6, 0xa000) | (5, 0, 0x21ff) | (6, 5, 0x6000)
            ));
            2
        }
        Error::Alias {
            input: 1,
            operand,
            address,
            bus,
            alias,
            target,
        } => {
            assert_eq!(bus, alias); // MPR7 keeps its identity mapping.
            assert!(matches!(
                (variant, operand, address, alias, target),
                (1 | 2, 8, 0xa001, 0xe001, StorageTarget::Protected(0))
                    | (
                        11,
                        4,
                        0xa100,
                        0xe100,
                        StorageTarget::Image(ImagePart::Instruction(3))
                    )
                    | (
                        12,
                        0,
                        0x2100,
                        0xe100,
                        StorageTarget::Image(ImagePart::Instruction(3))
                    )
            ));
            3
        }
        Error::Image(ImageError::Memory(Violation::Operand {
            input: 1,
            operand: 0,
            kind: Write,
            reason: Reason::Address(alignment::Error::Unresolved),
        })) => {
            assert_eq!(variant, 17);
            4
        }
        Error::Image(ImageError::Memory(Violation::Operand {
            kind,
            reason: Reason::Outside { bytes },
            ..
        })) => {
            assert_eq!(bytes.first(), bytes.last());
            assert_eq!(hole, Some(Hole::Logical(kind, bytes.first())));
            5
        }
        Error::Bus {
            logical,
            address,
            kind,
            reason: Reason::Outside { bytes },
            ..
        } => {
            assert_eq!(address, bytes.first());
            assert_eq!(address, bytes.last());
            assert_eq!(logical & 0x1fff, address & 0x1fff);
            assert_eq!(hole, Some(Hole::Bus(kind, address)));
            6
        }
        e => panic!("unexpected transfer failure in variant {variant}: {e:?}"),
    }
}

fn transfer(op: u8, variant: u32) -> Vec<u32> {
    let code = program(op, variant);
    let prepared = Image::<HuC6280>::new(&code).prepare().unwrap();
    let at = AnalysisPoint::new(PC, TState::Clear);
    let map = pages(variant);
    let registers = match variant {
        8 | 12 => &[(StackPointer, 0)][..],
        17 => &[],
        _ => &[(StackPointer, 0xff)],
    };
    let logical = Policy {
        readable: &[ByteSpan::new(0, 65536).unwrap()],
        writable: &[ByteSpan::new(0, 65536).unwrap()],
        protected: &[ByteSpan::new(0xe001, 1).unwrap()],
    };
    let bus = Policy {
        readable: &[ByteSpan::new(0, 1 << 21).unwrap()],
        writable: &[ByteSpan::new(0, 1 << 21).unwrap()],
        protected: &[],
    };
    let check = |l: Policy<'_>, b: Policy<'_>, hole| {
        let report = prepared.verify_pages(at, registers, map, &l, &b);
        let compact = prepared.check_pages(at, registers, map, &l, &b);
        let (class, events) = match report {
            Ok(proof) => {
                prepared
                    .check_page_certificate(at, registers, map, &l, &b, &proof.certificate())
                    .unwrap();
                (0, accesses(&proof, variant))
            }
            Err(e) => (failure(e, variant, hole), vec![]),
        };
        assert_eq!(
            class,
            compact.map_or_else(|e| failure(e, variant, hole), |_| 0)
        );
        (class, events)
    };
    let (class, events) = check(logical, bus, None);
    let mut result = vec![class, events.len() as u32];
    result.extend(events.iter().flatten());
    for hole in [
        Hole::Logical(Write, 0x21ff),
        Hole::Logical(Read, 0x21fd),
        Hole::Logical(Read, 0x6001),
        Hole::Logical(Write, 0xa001),
        Hole::Bus(Write, 0x121fe),
        Hole::Bus(Read, 0x121ff),
        Hole::Bus(Read, 0x8001),
        Hole::Bus(Write, 0x10000),
    ] {
        let (mut l, mut b) = (logical, bus);
        let (policy, kind, addr, end) = match hole {
            Hole::Logical(k, a) => (&mut l, k, a, 0xffff),
            Hole::Bus(k, a) => (&mut b, k, a, 0x1fffff),
        };
        let grants = [
            ByteSpan::new(0, addr).unwrap(),
            ByteSpan::new(addr + 1, end - addr).unwrap(),
        ];
        match kind {
            Read => policy.readable = &grants,
            Write => policy.writable = &grants,
        }
        let (outcome, observed) = check(l, b, Some(hole));
        if outcome == 0 {
            assert_eq!(observed, events);
        }
        result.push(u32::from(outcome == 0));
    }
    result
}

pub(super) fn compare(rows: &mut Rows) {
    for op in [0x73, 0xc3, 0xd3, 0xe3, 0xf3] {
        for variant in 0..=17 {
            rows.check(
                "page-transfer",
                &[op.into(), variant],
                transfer(op, variant),
            );
        }
    }
}
