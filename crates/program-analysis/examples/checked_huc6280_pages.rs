// Run with `cargo run -p program-analysis --no-default-features --features huc6280 --example checked_huc6280_pages`.
// The caller establishes the incoming MPRs, the accumulator at TAM
// and the absence of further remapping during TII.
use huc6280::decode_bytes;
use program_analysis::{
    ByteSpan,
    memory::{
        Policy, StorageError,
        block::{Block, MappedViolation, Phase},
        huc6280::PageMap,
    },
};

fn main() {
    let before = PageMap::new([
        None,
        Some(9),
        Some(3),
        Some(4),
        Some(5),
        Some(7),
        None,
        Some(7),
    ]);
    let instruction = decode_bytes(&[0x73, 0xff, 0x5f, 0xff, 0x9f, 3, 0]).unwrap();
    let copy = Block::huc6280(&instruction, 0xff).unwrap(); // TII $5fff,$9fff,3
    let stack = ByteSpan::new(0x21fd, 3).unwrap();
    let policy = Policy {
        readable: &[stack, ByteSpan::new(0x5fff, 3).unwrap()],
        writable: &[stack, ByteSpan::new(0x9fff, 3).unwrap()],
        protected: &[ByteSpan::new(0xe001, 1).unwrap()],
    };

    // The last destination is at $a001. It has the same bus address
    // as the protected byte even though the logical check succeeds.
    copy.verify_memory(&policy).unwrap();
    assert_eq!(before.bus(0xa001).unwrap(), 0xe001);
    assert!(matches!(
        copy.verify_mapped_memory(&before.windows(0), &policy),
        Err(MappedViolation::Alias { event, alias: 0xe001, .. })
            if event.phase == Phase::Payload(2)
    ));

    // With A=6, TAM #$20 changes MPR5 before the transfer. MPR7
    // remains unchanged. No transfer event needs MPR0 or MPR6.
    let tam = decode_bytes(&[0x53, 0x20]).unwrap();
    let after = before.after_tam(&tam, Some(6)).unwrap();
    assert_eq!(after.bus(0xa001).unwrap(), 0xc001);
    assert_eq!(after.bus(0xe001).unwrap(), 0xe001);
    let windows = after.windows(0);
    copy.verify_mapped_memory(&windows, &policy).unwrap();
    assert_eq!(copy.first_mapped_dependency(&windows).unwrap(), None);

    // Without an accumulator fact, the second write is unresolved.
    let unknown = before.after_tam(&tam, None).unwrap();
    assert_eq!(
        copy.verify_mapped_memory(&unknown.windows(0), &policy),
        Err(MappedViolation::Storage(StorageError::Unmapped(0xa000)))
    );
}
