//! Run with `cargo run -p program-analysis --example checked_repeat`.
//! Entry values precede the first byte. Payloads use logical addresses.
use program_analysis::{
    ByteSpan,
    memory::{
        Policy, Reason,
        block::{Block, Phase, Z80Entry},
    },
};

fn main() {
    let op = z80::decode_bytes(&[0xed, 0xb0]).unwrap(); // LDIR
    let block = Block::z80(
        op.instruction(),
        Z80Entry {
            hl: 0xfffe,
            de: Some(0x8000),
            bc: 4,
        },
    )
    .unwrap();
    let readable = [
        ByteSpan::new(0xfffe, 2).unwrap(),
        ByteSpan::new(0, 2).unwrap(),
    ];
    let writable = [ByteSpan::new(0x8000, 4).unwrap()];
    let policy = Policy {
        readable: &readable,
        writable: &writable,
        protected: &[],
    };
    block.verify_memory(&policy).unwrap();
    assert_eq!(block.step(2).unwrap().read, 0);
    assert!(block.first_dependency().is_none());

    let protected = [ByteSpan::new(0x8003, 1).unwrap()];
    let denied = block
        .verify_memory(&Policy {
            protected: &protected,
            ..policy
        })
        .unwrap_err();
    assert_eq!(denied.event.phase, Phase::Payload(3));
    assert_eq!(
        denied.reason,
        Reason::Protected {
            region: 0,
            address: 0x8003
        }
    );

    // CPIR might stop on the first byte, but its other reads need permission too.
    let op = z80::decode_bytes(&[0xed, 0xb1]).unwrap();
    let search = Block::z80(
        op.instruction(),
        Z80Entry {
            hl: 0xfffe,
            de: None,
            bc: 4,
        },
    )
    .unwrap();
    assert_eq!(search.lengths(), 1..=4);
    let denied = search
        .verify_memory(&Policy {
            readable: &readable[..1],
            ..Policy::default()
        })
        .unwrap_err();
    assert_eq!(denied.event.phase, Phase::Payload(2));
}
