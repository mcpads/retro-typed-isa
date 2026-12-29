// The code stays in bank $12. Its first byte is visible through page
// two if TAM installs $12 instead of the intended data bank $34.
use huc6280::{AnalysisPoint, HuC6280, TState, decode_bytes};
use program_analysis::{
    ByteSpan,
    memory::{Image, ImagePart, PageImageError, Policy, StorageTarget, huc6280::PageMap},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut initial = [None; 8];
    initial[4] = Some(0x12);
    let pages = PageMap::new(initial);
    let logical = Policy {
        writable: &[ByteSpan::new(0x4000, 1).unwrap()],
        ..Default::default()
    };
    // Allow both candidates on the CPU bus to isolate image protection.
    let bus = Policy {
        writable: &[
            ByteSpan::new(0x68000, 1).unwrap(),
            ByteSpan::new(0x24000, 1).unwrap(),
        ],
        ..Default::default()
    };
    let check = |bank| {
        let code = [
            (0x8000, decode_bytes(&[0xa9, bank]).unwrap()), // LDA #bank
            (0x8002, decode_bytes(&[0x53, 4]).unwrap()),    // TAM #4 selects MPR2
            (0x8004, decode_bytes(&[0x8d, 0, 0x40]).unwrap()), // STA $4000
        ];
        Image::<HuC6280>::new(&code).prepare()?.verify_pages(
            AnalysisPoint::new(0x8000, TState::Clear),
            &[],
            pages,
            &logical,
            &bus,
        )
    };
    let result = check(0x34)?;
    assert_eq!(result.accesses(2).unwrap()[0].bus.first(), 0x68000);
    assert!(matches!(
        check(0x12),
        Err(PageImageError::Alias {
            input: 2,
            operand: 0,
            address: 0x4000,
            bus: 0x24000,
            alias: 0x8000,
            target: StorageTarget::Image(ImagePart::Instruction(0)),
        })
    ));
    println!("TAM maps the store to bus $68000. Bank $12 would overwrite the first opcode.");
    Ok(())
}
