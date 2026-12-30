// Two routes select different stacks. Both reach TII with N=Z=0.
use huc6280::{AnalysisPoint, HuC6280, TState, decode_bytes};
use program_analysis::{
    ByteSpan,
    memory::{CertificateError, Image, PageImageError, Policy, huc6280::PageMap},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let code = [
        (0xe000, decode_bytes(&[0xd0, 9])?),   // BNE $e00b
        (0xe002, decode_bytes(&[0xa2, 0])?),   // LDX #0
        (0xe004, decode_bytes(&[0x9a])?),      // TXS
        (0xe005, decode_bytes(&[0xa9, 2])?),   // LDA #2
        (0xe007, decode_bytes(&[0x53, 2])?),   // TAM #2
        (0xe009, decode_bytes(&[0x80, 7])?),   // BRA $e012
        (0xe00b, decode_bytes(&[0xa2, 255])?), // LDX #255
        (0xe00d, decode_bytes(&[0x9a])?),      // TXS
        (0xe00e, decode_bytes(&[0xa9, 3])?),   // LDA #3
        (0xe010, decode_bytes(&[0x53, 2])?),   // TAM #2
        (0xe012, decode_bytes(&[0x73, 0, 0x40, 0, 0x60, 1, 0])?), // TII
    ];
    let image = Image::<HuC6280>::new(&code).prepare()?;
    let start = AnalysisPoint::new(0xe000, TState::Clear);
    let pages = PageMap::new([None, None, Some(4), Some(5), None, None, None, Some(7)]);
    let logical = Policy {
        readable: &[
            ByteSpan::new(0x2100, 256).unwrap(),
            ByteSpan::new(0x4000, 1).unwrap(),
        ],
        writable: &[
            ByteSpan::new(0x2100, 256).unwrap(),
            ByteSpan::new(0x6000, 1).unwrap(),
        ],
        protected: &[],
    };
    let bus = Policy {
        readable: &[ByteSpan::ALL],
        writable: &[ByteSpan::ALL],
        // Neither bank 3 with S=0 nor bank 2 with S=255 can occur.
        protected: &[
            ByteSpan::new(0x6100, 1).unwrap(),
            ByteSpan::new(0x41fd, 1).unwrap(),
        ],
    };
    assert!(matches!(
        image.check_pages(start, &[], pages, &logical, &bus),
        Err(PageImageError::Bus { .. })
    ));
    let checked = image.verify_guarded_pages(start, &[], pages, &logical, &bus)?;
    let mut proof = checked.certificate();
    image.check_guarded_page_certificate(start, &[], pages, &logical, &bus, &proof)?;
    let join = (0..code.len())
        .find(|&i| checked.graph().input_index(i) == Some(10))
        .unwrap();
    // Each pairing gives three saves, a read, a write and three pulls.
    assert_eq!(checked.accesses(join).unwrap().len(), 16);
    proof.states[join].retain(|row| row.values[3] == Some(0));
    assert!(matches!(
        image.check_guarded_page_certificate(start, &[], pages, &logical, &bus, &proof),
        Err(CertificateError::MissingSuccessor { successor: 10, .. })
    ));
    Ok(())
}
