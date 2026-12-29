// Supply an inductive proposal directly. Neither instruction makes
// any assumption about the initial value of the destination page.
use huc6280::{AnalysisPoint, HuC6280, RegisterLocation::Accumulator, TState, decode_bytes};
use program_analysis::{
    ByteSpan,
    memory::{
        CertificateError, Image, PageCertificate, PageClaim, PageImageError, Policy,
        huc6280::PageMap,
    },
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let code = [
        (0x8000, decode_bytes(&[0x53, 4])?),       // TAM #$04
        (0x8002, decode_bytes(&[0x8d, 0, 0x40])?), // STA $4000
    ];
    let image = Image::<HuC6280>::new(&code).prepare()?;
    let mut initial = [None; 8];
    initial[4] = Some(4);
    let logical = Policy {
        writable: &[ByteSpan::new(0x4000, 1).unwrap()],
        ..Default::default()
    };
    let bus = Policy {
        writable: &[ByteSpan::new(0xc000, 1).unwrap()],
        ..Default::default()
    };
    let check = |claim: &PageCertificate| {
        image.check_page_certificate(
            AnalysisPoint::new(0x8000, TState::Clear),
            &[(Accumulator, 6)],
            PageMap::new(initial),
            &logical,
            &bus,
            claim,
        )
    };
    let mut frame = PageClaim::default();
    frame.mpr[4] = Some(vec![4]); // both instructions fetch here
    let mut entry = frame.clone();
    entry.a = Some(vec![6]);
    let mut proposal = PageCertificate {
        states: vec![entry, frame],
    };
    proposal.states[1].mpr[2] = Some(vec![6]);
    check(&proposal)?;

    // Omitting the required bank breaks the edge, even before the store.
    proposal.states[1].mpr[2] = Some(vec![7]);
    assert!(matches!(
        check(&proposal),
        Err(CertificateError::MissingSuccessor { .. })
    ));

    // A superset covers the edge. Its extra store needs permission too.
    proposal.states[1].mpr[2] = Some(vec![6, 7]);
    assert!(matches!(
        check(&proposal),
        Err(CertificateError::Obligation(PageImageError::Bus {
            address: 0xe000,
            ..
        }))
    ));
    Ok(())
}
