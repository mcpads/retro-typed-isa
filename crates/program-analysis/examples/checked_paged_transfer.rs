// Run with `cargo run -p program-analysis --no-default-features --features huc6280 --example checked_paged_transfer`.
// The image supplies both the value loaded into A and the TAM that
// selects MPR5. The caller supplies S, initial pages and permissions.
use huc6280::{AnalysisPoint, HuC6280, RegisterLocation::StackPointer, TState, decode_bytes};
use program_analysis::{
    ByteSpan,
    memory::{Image, PageImageError, Policy, StorageTarget, huc6280::PageMap},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pages = PageMap::new([
        None,
        Some(9),
        Some(3),
        Some(4),
        Some(5),
        Some(7),
        None,
        Some(7),
    ]);
    let span = |start, len| ByteSpan::new(start, len).unwrap();
    let stack = span(0x21fd, 3);
    let logical = Policy {
        readable: &[stack, span(0x5fff, 3)],
        writable: &[stack, span(0x9fff, 3)],
        protected: &[span(0xe001, 1)],
    };
    let saved = span(0x121fd, 3);
    let bus = Policy {
        readable: &[saved, span(0x7fff, 3)],
        // Allow both candidate banks so the alias check decides.
        writable: &[saved, span(0xbfff, 1), span(0xc000, 2), span(0xe000, 2)],
        protected: &[],
    };
    let check = |bank| {
        let code = [
            (0xe100, decode_bytes(&[0xa9, bank]).unwrap()), // LDA #bank
            (0xe102, decode_bytes(&[0x53, 0x20]).unwrap()), // TAM #$20
            // TII $5fff,$9fff,3 spans two source and two destination pages.
            (
                0xe104,
                decode_bytes(&[0x73, 0xff, 0x5f, 0xff, 0x9f, 3, 0]).unwrap(),
            ),
            (0xe10b, decode_bytes(&[0xea]).unwrap()), // NOP
        ];
        Image::<HuC6280>::new(&code).prepare()?.verify_pages(
            AnalysisPoint::new(0xe100, TState::Clear),
            &[(StackPointer, 0xff)],
            pages,
            &logical,
            &bus,
        )
    };
    let report = check(6)?;
    let events = report.accesses(2).unwrap();
    assert_eq!(events.len(), 12); // Three saves, three read/write pairs and three pulls.
    assert_eq!(events[8].logical.first(), 0xa001);
    assert_eq!(events[8].bus.first(), 0xc001);
    assert!(matches!(
        check(7),
        Err(PageImageError::Alias {
            input: 2,
            operand: 8,
            address: 0xa001,
            bus: 0xe001,
            alias: 0xe001,
            target: StorageTarget::Protected(0),
        })
    ));
    println!("Bank 6 passes. With bank 7 the last TII write would change protected byte $e001.");
    Ok(())
}
