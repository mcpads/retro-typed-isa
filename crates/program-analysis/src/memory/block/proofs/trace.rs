//! Time is counted from the Y push. Compare an arbitrary payload or
//! restore read with every candidate write by symbolic event time.
//! No inverse cursor calculation appears in the specification.
use crate::{
    ByteSpan,
    alignment::Access,
    memory::block::{Block, Event, Phase, Saved},
};
use huc6280::{Instruction, Operand};
use typed_isa_core::{AccessKind, AccessOccurrence};

fn saved(k: Saved) -> u32 {
    match k {
        Saved::Y => 0,
        Saved::A => 1,
        Saved::X => 2,
    }
}

#[kani::proof]
#[kani::unwind(5)]
fn earliest_writer() {
    // HuC6280 software manual, special format 3 and TAI/TDD/TIA/TII/TIN.
    let op = [0x73, 0xc3, 0xd3, 0xe3, 0xf3][usize::from(kani::any::<u8>() % 5)];
    let (source, destination, length, sp): (u16, u16, u16, u8) = kani::any();
    let ins = Instruction::from_opcode(
        op,
        Operand::BlockTransfer {
            source,
            destination,
            length,
        },
    )
    .unwrap();
    let b = Block::huc6280(&ins, sp).unwrap();
    let n = if length == 0 {
        65536
    } else {
        u32::from(length)
    };
    let stack = |k: u32| 0x2100 + (u32::from(sp) + 256 - k) % 256;
    let visit = |origin: u16, i: u32| {
        let x = i64::from(origin);
        let d = i64::from(i);
        (if op == 0xc3 { x - d } else { x + d }).rem_euclid(65536) as u32
    };
    let write = |i: u32| {
        visit(
            destination,
            match op {
                0xd3 => 0,
                0xe3 => i % 2,
                _ => i,
            },
        )
    };

    let i = u32::from(kani::any::<u16>());
    let restore: bool = kani::any();
    let (phase, byte, time) = if restore {
        let k = i % 3;
        let reg = [Saved::X, Saved::A, Saved::Y][k as usize];
        (Phase::Restore(reg), stack(2 - k), 3 + 2 * n + k)
    } else {
        kani::assume(i < n);
        let src = visit(source, if op == 0xf3 { i % 2 } else { i });
        (Phase::Payload(i), src, 3 + 2 * i)
    };
    let bytes = ByteSpan::new(byte, 1).unwrap();
    let read = Event {
        phase,
        access: Access {
            kind: AccessKind::Read,
            bytes,
        },
        occurrence: AccessOccurrence::Always,
    };
    // A returned writer is a real preceding event at this byte.
    let found = b.prior_write(read).map(|w| {
        assert!(w.access.kind == AccessKind::Write);
        assert!(w.occurrence == AccessOccurrence::Always);
        assert!(w.access.bytes == bytes);
        let t = match w.phase {
            Phase::Save(r) => {
                assert!(!restore && stack(saved(r)) == byte);
                saved(r)
            }
            Phase::Payload(j) => {
                assert!(j < n && write(j) == byte);
                4 + 2 * j
            }
            Phase::Restore(_) => panic!("a pull cannot be a writer"),
        };
        assert!(t < time);
        t
    });
    // Every relevant prior store implies a result no later than it.
    // Together these obligations also establish the no-writer case.
    let j = u32::from(kani::any::<u16>());
    if j < n && 4 + 2 * j < time && write(j) == byte {
        assert!(found.unwrap() <= 4 + 2 * j);
    }
    let k = j % 3;
    if !restore && stack(k) == byte {
        assert!(found.unwrap() <= k);
    }
}
