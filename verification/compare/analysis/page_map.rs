//! HuC6280 hardware manual §2.2 and software manual special formats.
//! Read MPRs through TMA, observe bus bytes and exercise the storage
//! windows with real transfer instructions, including their stack traffic.
use super::Rows;
use huc6280::{SemanticError, decode_bytes};
use program_analysis::{
    ByteSpan,
    memory::{
        Policy, Reason, StorageError, StorageWindow,
        block::{Block, MappedViolation},
        huc6280::{PageError, PageMap},
    },
};
use typed_isa_core::AccessKind::{Read, Write};

const SPACE: u32 = 23;
const MASKS: [u8; 11] = [0, 1, 2, 4, 8, 16, 32, 64, 128, 0x14, 0xff];
const INITIAL: [Option<u8>; 8] = [
    Some(0),
    Some(1),
    Some(42),
    Some(128),
    Some(67),
    Some(43),
    None,
    Some(255),
];

fn bus(map: &PageMap, windows: &[StorageWindow], logical: u16) -> u32 {
    let address = match map.bus(logical) {
        Ok(n) if n < 0x20_0000 => Some(n),
        Err(PageError::Unmapped(at)) if at == logical => None,
        other => panic!("unexpected mapping of {logical:#06x}: {other:?}"),
    };
    // A uniform shift of window offsets would preserve every alias.
    // Check each observed identity against the absolute bus result.
    let byte = u32::from(logical);
    let mut views = windows
        .iter()
        .filter(|w| (w.logical.first()..=w.logical.last()).contains(&byte))
        .map(|w| (w.space, w.offset + (byte - w.logical.first())));
    assert_eq!(views.next(), address.map(|n| (SPACE, n)));
    assert!(views.next().is_none());
    address.unwrap_or(0x20_0000)
}

fn tam(mask: u8, a: Option<u8>) -> Vec<u32> {
    let ins = decode_bytes(&[0x53, mask]).unwrap();
    let map = PageMap::new(INITIAL).after_tam(&ins, a).unwrap();
    let windows = map.windows(SPACE);
    let mut result = Vec::new();
    for selector in MASKS {
        let read = decode_bytes(&[0x43, selector]).unwrap();
        result.push(match map.tma(&read) {
            Ok(byte) => byte.map_or(256, u32::from),
            Err(PageError::Semantics(SemanticError::UnspecifiedMappingRead { mask }))
                if mask == selector =>
            {
                257
            }
            other => panic!("unexpected TMA result: {other:?}"),
        });
    }
    for (page, value) in map.registers().into_iter().enumerate() {
        // Entries 1..=8 of MASKS are the eight one-register reads.
        assert_eq!(result[page + 1], value.map_or(256, u32::from));
        for offset in [0, 0x1256, 0x1fff] {
            result.push(bus(&map, &windows, page as u16 * 8192 + offset));
        }
    }
    result
}

fn mapping(variant: u32) -> PageMap {
    let mut mpr = INITIAL;
    mpr[6] = Some(6);
    match variant {
        0 => (),
        1 => mpr[4] = Some(42),  // Mirror the source page.
        2 => mpr[5] = Some(128), // Mirror the next source page.
        3 => mpr[5] = None,
        4 => mpr[1] = None,
        5 => mpr[3] = None,
        6 => mpr[6] = None,
        _ => unreachable!(),
    }
    PageMap::new(mpr)
}

fn check_gap(block: Block, variant: u32, at: u32, protected: Option<u32>) {
    assert!(protected == Some(at) || block.events().any(|e| e.access.bytes.first() == at));
    assert!(matches!(
        (variant, at),
        (3, 0xa000..=0xbfff) | (4, 0x2000..=0x3fff) | (5, 0x6000..=0x7fff) | (6, 0xc000..=0xdfff)
    ));
}

// Several checks may reject the same operation. Require evidence for
// the reported cause without choosing a priority between violations.
fn allowed(block: Block, variant: u32, windows: &[StorageWindow], policy: &Policy<'_>) -> u32 {
    let protected = policy.protected.first().map(|p| p.first());
    match block.verify_mapped_memory(windows, policy) {
        Ok(()) => return 1,
        Err(MappedViolation::Storage(StorageError::Unmapped(at))) => {
            check_gap(block, variant, at, protected);
        }
        Err(MappedViolation::Logical(v)) => {
            assert!(block.events().any(|e| e == v.event));
            let access = v.event.access;
            match v.reason {
                Reason::Outside { bytes } => {
                    assert_eq!(bytes, access.bytes);
                    let grants = match access.kind {
                        Read => policy.readable,
                        Write => policy.writable,
                    };
                    assert!(
                        grants
                            .iter()
                            .all(|p| bytes.last() < p.first() || p.last() < bytes.first())
                    );
                }
                Reason::Protected { region: 0, address } => {
                    assert_eq!(access.kind, Write);
                    assert_eq!(access.bytes.first(), address);
                    assert_eq!(Some(address), protected);
                }
                other => panic!("unexpected logical denial: {other:?}"),
            }
        }
        Err(MappedViolation::Alias {
            event,
            region: 0,
            alias,
        }) => {
            assert!(block.events().any(|e| e == event));
            assert_eq!(event.access.kind, Write);
            assert_eq!(Some(alias), protected);
            assert!(matches!(
                (variant, event.access.bytes.first(), alias),
                (1, 0x9fff, 0x5fff) | (2, 0xa000, 0x6000) | (2, 0xa001, 0x6001)
            ));
        }
        other => panic!("unexpected mapped denial: {other:?}"),
    }
    0
}

fn except(address: u32) -> [ByteSpan; 2] {
    [
        ByteSpan::new(0, address).unwrap(),
        ByteSpan::new(address + 1, 0xffff - address).unwrap(),
    ]
}

fn transfer(opcode: u8, variant: u32) -> Vec<u32> {
    // Source $5FFF, destination $9FFF, count 3, incoming S=0.
    let ins = decode_bytes(&[opcode, 0xff, 0x5f, 0xff, 0x9f, 3, 0]).unwrap();
    let block = Block::huc6280(&ins, 0).unwrap();
    let map = mapping(variant);
    let windows = map.windows(SPACE);
    let mut result = Vec::new();
    let directions = [
        Write, Write, Write, Read, Write, Read, Write, Read, Write, Read, Read, Read,
    ];
    assert_eq!(block.events().count(), directions.len());
    for (event, kind) in block.events().zip(directions) {
        assert_eq!(event.access.kind, kind);
        let bytes = event.access.bytes;
        assert_eq!(bytes.first(), bytes.last());
        result.push(bus(&map, &windows, bytes.first().try_into().unwrap()));
    }
    let full: &[ByteSpan] = &[ByteSpan::new(0, 65536).unwrap()];
    let policy = Policy {
        readable: full,
        writable: full,
        protected: &[],
    };
    result.push(allowed(block, variant, &windows, &policy));
    for at in [0x5fff, 0x6000, 0x6001, 0x21ff, 0xc000, 0xa001] {
        let protected = &[ByteSpan::new(at, 1).unwrap()];
        result.push(allowed(
            block,
            variant,
            &windows,
            &Policy {
                protected,
                ..policy
            },
        ));
    }
    // TAI revisits the first source byte. TIA revisits the first
    // destination. A hole at the third byte distinguishes the two.
    for (readable, writable) in [
        (full, &[][..]),
        (&[][..], full),
        (&except(0x6001)[..], full),
        (full, &except(0xa001)[..]),
    ] {
        let grant = Policy {
            readable,
            writable,
            protected: &[],
        };
        result.push(allowed(block, variant, &windows, &grant));
    }

    let index = |event| block.events().position(|e| e == event).unwrap() as u32;
    match block.first_mapped_dependency(&windows) {
        Err(StorageError::Unmapped(at)) => {
            check_gap(block, variant, at, None);
            result.push(0);
        }
        Ok(None) => result.push(1),
        Ok(Some(d)) => result.extend([2, index(d.reader), index(d.writer), d.space, d.offset]),
        other => panic!("unexpected dependency: {other:?}"),
    }
    result
}

fn span(variant: u32, first: u32, len: u32) -> Vec<u32> {
    let bytes = ByteSpan::new(first, len).unwrap();
    match mapping(variant).project(bytes, SPACE) {
        Err(PageError::Range(b)) if b == bytes => vec![0],
        Err(PageError::Unmapped(at)) => vec![1, at.into()],
        Ok(pieces) => {
            let mut result = vec![2, pieces.len() as u32];
            for w in pieces {
                result.extend([w.logical.first(), w.logical.last(), w.space, w.offset]);
            }
            result
        }
        other => panic!("unexpected projection: {other:?}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for mask in MASKS {
        for a in [Some(0), Some(255), None] {
            rows.check(
                "page-tam",
                &[mask.into(), a.map_or(256, u32::from)],
                tam(mask, a),
            );
        }
    }
    for opcode in [0x73, 0xc3, 0xd3, 0xe3, 0xf3] {
        for variant in 0..=6 {
            rows.check(
                "page-block",
                &[opcode.into(), variant],
                transfer(opcode, variant),
            );
        }
    }
    for variant in [0, 1, 3, 6] {
        for (first, len) in [
            (0, 1),
            (0x1fff, 2),
            (0x5ff0, 0x4012),
            (0x9fff, 2),
            (0xa123, 3),
            (0xbfff, 2),
            (0xffff, 1),
            (0, 65536),
            (0xffff, 2),
        ] {
            rows.check(
                "page-span",
                &[variant, first, len],
                span(variant, first, len),
            );
        }
    }
}
