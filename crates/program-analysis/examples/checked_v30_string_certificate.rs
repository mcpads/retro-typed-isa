// Offer two hand-written arrival rows. The verifier derives both MOVSB
// iterations and the following store from the original program.
use program_analysis::{
    ByteSpan,
    memory::{
        CertificateError, Image, ImageEntry, Policy,
        strings::{Direction::Forward, StringCertificate, StringState},
    },
};
use v30::{
    AnalysisPoint, CodeLocation, InterruptState,
    Location::{Register16, SegmentRegister},
    Register16 as W,
    SegmentRegister::{DS, ES},
    V30,
};

fn main() {
    let point = AnalysisPoint::new(
        CodeLocation {
            seg: 0x1000,
            off: 0,
        },
        InterruptState::Enabled,
    );
    // REP MOVSB / STOSB. The second read wraps SI to zero within DS.
    let code: Vec<_> = v30::verify_placed_program(&[0xf3, 0xa4, 0xaa], point.location)
        .unwrap()
        .into_iter()
        .map(|op| (op.location, op.instruction))
        .collect();
    let image = Image::<V30>::new(&code).prepare().unwrap();
    let inputs = [
        (Register16(W::CX), 2),
        (Register16(W::SI), 0xffff),
        (Register16(W::DI), 0xfe),
        (SegmentRegister(DS), 0x2000),
        (SegmentRegister(ES), 0x4000),
    ];
    let entry = ImageEntry {
        point,
        locations: &inputs.each_ref().map(|(r, _)| r.clone()),
        inputs: &inputs,
    };
    let row = |cx, si, di| StringState {
        direction: Forward,
        zero: None,
        carry: None,
        values: vec![cx, si, di, 0x2000, 0x4000]
            .into_iter()
            .map(Some)
            .collect(),
    };
    let mut certificate = StringCertificate {
        states: vec![vec![row(2, 0xffff, 0xfe)], vec![row(0, 1, 0x100)]],
    };
    let policy = Policy {
        readable: &[
            ByteSpan::new(0x2ffff, 1).unwrap(),
            ByteSpan::new(0x20000, 1).unwrap(),
        ],
        writable: &[ByteSpan::new(0x400fe, 3).unwrap()],
        protected: &[],
    };
    image
        .check_string_certificate(&entry, Some(Forward), &certificate, &policy)
        .unwrap();

    // The certificate cannot choose DF or omit the last copy.
    assert!(matches!(
        image.check_string_certificate(&entry, None, &certificate, &policy),
        Err(CertificateError::MissingEntry)
    ));
    certificate.states[1] = vec![row(1, 0, 0xff)];
    assert!(matches!(
        image.check_string_certificate(&entry, Some(Forward), &certificate, &policy),
        Err(CertificateError::MissingSuccessor {
            input: 0,
            successor: 1
        })
    ));
}
