//! Hudson software manual, special format 3. For three-byte transfers
//! list every access directly and look for a matching earlier store.
//! No range, address-inverse or transfer iterator is used as an oracle.
use super::*;
use program_analysis::memory::block::{
    Dependency, Event,
    Phase::{Payload, Restore, Save},
    Saved::{A, X, Y},
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::Always,
};

fn event(phase: Phase, kind: AccessKind, address: u16) -> Event {
    Event {
        phase,
        access: program_analysis::alignment::Access {
            kind,
            bytes: span(u32::from(address), 1),
        },
        occurrence: Always,
    }
}

fn reference(sp: u8, reads: [u16; 3], writes: [u16; 3]) -> [Event; 12] {
    let [y, a, x] = [0, 1, 2].map(|d| 0x2100 + (u16::from(sp) + 256 - d) % 256);
    [
        event(Save(Y), Write, y),
        event(Save(A), Write, a),
        event(Save(X), Write, x),
        event(Payload(0), Read, reads[0]),
        event(Payload(0), Write, writes[0]),
        event(Payload(1), Read, reads[1]),
        event(Payload(1), Write, writes[1]),
        event(Payload(2), Read, reads[2]),
        event(Payload(2), Write, writes[2]),
        event(Restore(X), Read, x),
        event(Restore(A), Read, a),
        event(Restore(Y), Read, y),
    ]
}

fn conflict(trace: &[Event; 12]) -> Option<Dependency> {
    for r in [3, 5, 7, 9, 10, 11] {
        for w in [0, 1, 2, 4, 6, 8] {
            if w < r && !(w < 3 && r >= 9) && trace[w].access.bytes == trace[r].access.bytes {
                return Some(Dependency {
                    writer: trace[w],
                    reader: trace[r],
                });
            }
        }
    }
    None
}

#[test]
fn chronological_pairs_across_the_stack_page() {
    for sp in 0..=255u8 {
        let slot = 0x2100 + u16::from(sp);
        for (src, dst) in [
            (slot - 2, slot - 1),
            (slot, 0xffff),
            (slot + 1, slot),
            (0xffff, slot - 2),
            (0, slot),
            (0x3000, 0x3002),
            (0x3000, 0x3000),
            (0xfffe, 0x21ff),
        ] {
            let inc = |n: u16| [n, n.wrapping_add(1), n.wrapping_add(2)];
            let dec = |n: u16| [n, n.wrapping_sub(1), n.wrapping_sub(2)];
            let alt = |n: u16| [n, n.wrapping_add(1), n];
            for (op, reads, writes) in [
                (0x73, inc(src), inc(dst)),
                (0xc3, dec(src), dec(dst)),
                (0xd3, inc(src), [dst; 3]),
                (0xe3, inc(src), alt(dst)),
                (0xf3, alt(src), inc(dst)),
            ] {
                let [a, b] = src.to_le_bytes();
                let [c, d] = dst.to_le_bytes();
                let ins = huc6280::decode_bytes(&[op, a, b, c, d, 3, 0]).unwrap();
                let block = Block::huc6280(&ins, sp).unwrap();
                let events = reference(sp, reads, writes);
                assert!(block.events().eq(events));
                assert_eq!(
                    block.first_dependency(),
                    conflict(&events),
                    "op={op:02x}, sp={sp:02x}, source={src:04x}, destination={dst:04x}"
                );
            }
        }
    }
}

#[test]
fn the_first_pull_can_depend_on_the_very_last_write() {
    // TAI alternates $fffa/$fffb. With S=0, Y at $2100 is overwritten
    // before X at $21fe. X is nevertheless read first. A stays at $21ff.
    let ins = huc6280::decode_bytes(&[0xf3, 0xfa, 0xff, 0, 0, 0xff, 0x21]).unwrap();
    let block = Block::huc6280(&ins, 0).unwrap();
    assert_eq!(
        block.first_dependency(),
        Some(Dependency {
            writer: event(Payload(0x21fe), Write, 0x21fe),
            reader: event(Restore(X), Read, 0x21fe),
        })
    );
}
