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
    check_continuation();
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

    // The logical spans are disjoint. Map the destination one byte ahead
    // in the same storage, including the source's wrap through zero.
    let window = |logical, offset| program_analysis::memory::StorageWindow {
        logical,
        space: 1,
        offset,
    };
    let map = [
        window(readable[0], 0),
        window(readable[1], 2),
        window(writable[0], 1),
    ];
    block.verify_mapped_memory(&map, &policy).unwrap();
    let dependency = block.first_mapped_dependency(&map).unwrap().unwrap();
    assert_eq!(dependency.writer.access.bytes.first(), 0x8000);
    assert_eq!(dependency.reader.access.bytes.first(), 0xffff);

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

// Include the following store in the same permission check.
fn check_continuation() {
    use program_analysis::{
        RegisterAnalysis,
        memory::{AllowedExit, ExitSite, Image, ImageContract, ImageEntry, Violation},
    };
    use z80::{
        ByteRegister::*,
        Instruction as I,
        Location::ByteRegister as Reg,
        Register16::{Bc, De, Hl},
        Z80,
    };
    let code = [
        (0, I::LdRRImm(Hl, 0x1000)),
        (3, I::LdRRImm(De, 0x8000)),
        (6, I::LdRRImm(Bc, 4)),
        (9, I::Ldir),
        (11, I::LdDEA),
    ];
    let regs = [H, L, B, C, D, E].map(Reg);
    let graph = RegisterAnalysis::<Z80>::analyze(&code, 0, &regs)
        .unwrap()
        .with_repeats()
        .unwrap();
    let policy = Policy {
        readable: &[ByteSpan::new(0x1000, 4).unwrap()],
        writable: &[ByteSpan::new(0x8000, 4).unwrap()],
        protected: &[],
    };
    assert_eq!(graph.values_before(4, &Reg(E)), Some(vec![4]));
    assert!(matches!(
        graph.verify_memory(&policy),
        Err(Violation::Operand { input: 4, reason: Reason::Outside { bytes }, .. })
            if bytes.first() == 0x8004
    ));
    // The listing ends at PC 12 after the extra byte store. Require an
    // independent proposal for every declared entry and the exact exit.
    let image = Image::<Z80>::new(&code).prepare().unwrap();
    let entries = [ImageEntry {
        point: 0,
        locations: &regs,
        inputs: &[],
    }];
    let exit = ExitSite {
        entry: 0,
        input: 4,
        slot_owner: None,
    };
    let contract = ImageContract {
        exits: &[(exit, AllowedExit::External(12))],
        old_reads: &[],
    };
    let claims = [graph.certificate()];
    assert!(
        image
            .check_certified_complete(&entries, &claims, &policy, &contract)
            .is_err()
    );
    let permitted = Policy {
        writable: &[ByteSpan::new(0x8000, 5).unwrap()],
        ..policy
    };
    image
        .check_certified_complete(&entries, &claims, &permitted, &contract)
        .unwrap();
}
