//! Hudson hardware manual §2.2. The selected memory page applies to
//! *all* accessed bytes, including a fetch after a return to the entry.
#![cfg(feature = "huc6280")]
use huc6280::{
    AnalysisPoint, HuC6280, Instruction,
    RegisterLocation::{Accumulator as A, StackPointer as S, X},
    TState, decode_bytes,
};
use program_analysis::{
    AnalysisError, ByteSpan,
    memory::{
        CertificateError::{InvalidState, MissingEntry, MissingSuccessor, Obligation, PointCount},
        Image, ImageError, PageCertificate, PageClaim, PageImageError as E, Policy,
        huc6280::PageMap,
    },
};

fn code(bytes: &[u8]) -> Vec<(u16, Instruction)> {
    let mut ops = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let op = decode_bytes(&bytes[i..]).unwrap();
        ops.push((0x8000 + i as u16, op));
        i += op.encoded_len();
    }
    ops
}

fn at() -> AnalysisPoint {
    AnalysisPoint::new(0x8000, TState::Clear)
}

fn cell(n: u8) -> Option<Vec<u8>> {
    Some(vec![n])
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

fn frame() -> PageClaim {
    let mut before = PageClaim::default();
    before.mpr[4] = cell(5);
    before
}

#[test]
fn a_loop_requires_the_returning_arrival_even_if_entry_and_permissions_still_pass() {
    // TAM #$04 / BRA -4. Initial page two is 3 and on the backedge it is 6.
    let mut ops = code(&[0x53, 4, 0x80, 0xfc]);
    ops.reverse();
    let image = Image::<HuC6280>::new(&ops).prepare().unwrap();
    let p = Policy::default();
    let check =
        |c: &PageCertificate| image.check_page_certificate(at(), &[(A, 6)], pages(), &p, &p, c);
    let mut first = frame();
    first.a = cell(6);
    first.mpr[2] = Some(vec![3, 6]);
    let mut second = first.clone();
    second.mpr[2] = cell(6);
    let mut cert = PageCertificate {
        states: vec![first, second],
    };
    check(&cert).unwrap();
    cert.states[0].mpr[2] = cell(3);
    assert!(matches!(
        check(&cert),
        Err(MissingSuccessor {
            input: 0,
            successor: 1
        })
    ));
    cert.states[0].mpr[2] = cell(6);
    assert!(matches!(check(&cert), Err(MissingEntry)));
    cert.states[0].mpr[2] = None;
    check(&cert).unwrap();
    cert.states[1].mpr[4] = Some(vec![5, 6]);
    cert.states[0].mpr[4] = Some(vec![5, 6]);
    assert!(matches!(
        check(&cert),
        Err(Obligation(E::Fetch {
            input: 1,
            actual: Some(0xc000),
            ..
        }))
    ));
}

#[test]
fn require_canonical_domains_distinct_entry_bindings_and_one_row_per_point() {
    let ops = code(&[0xea]);
    let image = Image::<HuC6280>::new(&ops).prepare().unwrap();
    let p = Policy::default();
    let check = |regs: &[_], c: &PageCertificate| {
        image.check_page_certificate(at(), regs, pages(), &p, &p, c)
    };
    let mut cert = PageCertificate {
        states: vec![frame()],
    };
    check(&[], &cert).unwrap();
    assert!(matches!(
        check(&[(A, 0), (A, 0)], &cert),
        Err(Obligation(E::Image(ImageError::Analysis(
            AnalysisError::Input(1)
        ))))
    ));
    for bad in [vec![], vec![1, 1], vec![3, 2]] {
        cert.states[0].s = Some(bad);
        assert!(matches!(
            check(&[], &cert),
            Err(InvalidState { input: 0, state: 3 })
        ));
    }
    cert.states[0].s = Some((0..=255).collect());
    assert!(matches!(check(&[], &cert), Err(MissingEntry)));
    check(&[(S, 255)], &cert).unwrap();
    cert.states.clear();
    assert!(matches!(
        check(&[], &cert),
        Err(PointCount {
            expected: 1,
            actual: 0
        })
    ));
}

#[test]
fn a_wider_index_has_to_cover_every_store_and_the_processor_wrap() {
    // INX / STA $3fff,X. Entry X=$ff. An additional incoming 0
    // adds a store to $4000, outside the narrow logical grant.
    let ops = code(&[0xe8, 0x9d, 0xff, 0x3f]);
    let image = Image::<HuC6280>::new(&ops).prepare().unwrap();
    let logical = Policy {
        writable: &[ByteSpan::new(0x3fff, 1).unwrap()],
        ..Default::default()
    };
    let bus = Policy {
        writable: &[ByteSpan::ALL],
        ..Default::default()
    };
    let check = |c: &PageCertificate| {
        image.check_page_certificate(at(), &[(X, 255)], pages(), &logical, &bus, c)
    };
    let mut before = frame();
    before.x = cell(255);
    before.mpr[1] = cell(9);
    before.mpr[2] = cell(3);
    let mut after = before.clone();
    after.x = cell(0);
    let mut cert = PageCertificate {
        states: vec![before, after],
    };
    check(&cert).unwrap();
    cert.states[0].x = Some(vec![0, 255]);
    assert!(matches!(
        check(&cert),
        Err(MissingSuccessor {
            input: 0,
            successor: 1
        })
    ));
    cert.states[1].x = Some(vec![0, 1]);
    assert!(matches!(
        check(&cert),
        Err(Obligation(E::Image(ImageError::Memory(_))))
    ));
}

#[test]
fn block_certificate_rechecks_all_saves_transfers_and_pulls_against_the_original_map() {
    // LDA #6 / TAM #$20 / TII $5fff,$9fff,3 / NOP
    let ops = code(&[
        0xa9, 6, 0x53, 0x20, 0x73, 0xff, 0x5f, 0xff, 0x9f, 3, 0, 0xea,
    ]);
    let image = Image::<HuC6280>::new(&ops).prepare().unwrap();
    let stack = ByteSpan::new(0x21fd, 3).unwrap();
    let logical = Policy {
        readable: &[stack, ByteSpan::new(0x5fff, 3).unwrap()],
        writable: &[stack, ByteSpan::new(0x9fff, 3).unwrap()],
        protected: &[ByteSpan::new(0xe001, 1).unwrap()],
    };
    let bus = Policy {
        readable: &[ByteSpan::ALL],
        writable: &[ByteSpan::ALL],
        protected: &[],
    };
    let check = |p: &Policy<'_>, c: &PageCertificate| {
        image.check_page_certificate(at(), &[(S, 255)], pages(), &logical, p, c)
    };
    let mut initial = frame();
    initial.mpr[1] = cell(9);
    initial.mpr[2] = cell(3);
    initial.mpr[3] = cell(4);
    initial.s = cell(255);
    let mut loaded = initial.clone();
    loaded.a = cell(6);
    let mut copying = loaded.clone();
    copying.mpr[5] = cell(6);
    let mut last = frame();
    last.s = cell(255);
    let mut cert = PageCertificate {
        states: vec![initial, loaded, copying, last],
    };
    check(&bus, &cert).unwrap();
    let report = image
        .verify_pages(at(), &[(S, 255)], pages(), &logical, &bus)
        .unwrap();
    check(&bus, &report.certificate()).unwrap();
    // The final pull from $21ff is mandatory and selects bank nine.
    let hole = Policy {
        readable: &[ByteSpan::new(0, 0x121ff).unwrap()],
        ..bus
    };
    assert!(matches!(
        check(&hole, &cert),
        Err(Obligation(E::Bus {
            input: 2,
            operand: 11,
            address: 0x121ff,
            ..
        }))
    ));
    cert.states[3].a = cell(6);
    assert!(matches!(
        check(&bus, &cert),
        Err(MissingSuccessor {
            input: 2,
            successor: 3
        })
    ));
    cert.states[3].a = None;
    cert.states[2].mpr[5] = Some(vec![6, 7]);
    assert!(matches!(
        check(&bus, &cert),
        Err(Obligation(E::Alias {
            input: 2,
            bus: 0xe001,
            ..
        }))
    ));
}
