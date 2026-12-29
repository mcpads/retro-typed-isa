use super::*;
use crate::{ByteSpan, alignment::Access};
use typed_isa_core::AccessOccurrence::Always;

fn save(r: Saved, sp: u8) -> Event {
    Event {
        phase: Phase::Save(r),
        access: Access {
            bytes: ByteSpan::new(0x2100 | u32::from(sp), 1).unwrap(),
            kind: AccessKind::Write,
        },
        occurrence: Always,
    }
}

// All collisions among three arbitrary projected storage bytes.
// A restore may only see a conflicting write *after* its own save.
#[kani::proof]
#[kani::unwind(6)]
fn stack_interference() {
    let keys: [Byte; 3] = kani::any();
    let sp: u8 = kani::any();
    let saves = [
        (keys[0], save(Saved::Y, sp)),
        (keys[1], save(Saved::A, sp.wrapping_sub(1))),
        (keys[2], save(Saved::X, sp.wrapping_sub(2))),
    ];
    let key: Byte = kani::any();
    let (reader, target, earliest) = match kani::any::<u8>() % 4 {
        0 => (Phase::Restore(Saved::X), keys[2], 3),
        1 => (Phase::Restore(Saved::A), keys[1], 2),
        2 => (Phase::Restore(Saved::Y), keys[0], 1),
        _ => (Phase::Payload(kani::any()), key, 0),
    };
    let mut expected = None;
    for index in (0..3).rev() {
        if index >= earliest && keys[index].0 == target.0 && keys[index].1 == target.1 {
            expected = Some(saves[index].1.phase);
        }
    }
    assert_eq!(
        prior_save(&saves, target, reader).map(|w| w.phase),
        expected
    );
}

// A projected byte has exactly the requested space and relative distance
// to the origin. Reject a gap even when a neighboring byte is mapped.
#[kani::proof]
#[kani::unwind(5)]
fn logical_byte() {
    let base: u32 = kani::any();
    let last: u32 = kani::any();
    let offset: u32 = kani::any();
    let space: u32 = kani::any();
    kani::assume(base <= last && last - base < u32::MAX && last - base <= u32::MAX - offset);
    let logical = ByteSpan::new(base, last - base + 1).unwrap();
    let table = Windows::new(&[StorageWindow {
        logical,
        offset,
        space,
    }])
    .unwrap();
    let address: u32 = kani::any();
    let event = Event {
        phase: Phase::Payload(0),
        access: Access {
            kind: AccessKind::Read,
            bytes: ByteSpan::new(address, 1).unwrap(),
        },
        occurrence: Always,
    };
    match table.byte(event) {
        Ok(piece) => {
            assert!(base <= address && address <= last);
            let (s, o) = piece.start();
            assert_eq!(s, space);
            assert_eq!(
                u64::from(o) + u64::from(base),
                u64::from(offset) + u64::from(address)
            );
            assert_eq!(piece.end(), (s, o));
        }
        Err(StorageError::Unmapped(n)) => {
            assert!(n == address && (address < base || address > last))
        }
        Err(_) => unreachable!(),
    }
}
