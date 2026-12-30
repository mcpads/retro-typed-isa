// A guarded paired-single store under three different store types.
// The caller supplies every address, permission and GQR value.
use powerpc_gekko_750cl::{
    AnalysisPoint, GeneralRegister, Location, PowerPcGekko, QuantizationRegister, decode_gekko_word,
};
use program_analysis::{
    ByteSpan,
    alignment::Error,
    memory::{Image, ImageError, Policy, Reason, Violation},
};

fn main() {
    // psq_st f1,-4(r3),0,2. W=0 writes two elements using ST_TYPE of GQR2.
    let code = [(0x1000, decode_gekko_word(0xf023_2ffc, 0x1000).unwrap())];
    let image = Image::<PowerPcGekko>::new(&code).prepare().unwrap();
    let base = Location::GeneralRegister(GeneralRegister::new(3).unwrap());
    let gqr = Location::QuantizationRegister(QuantizationRegister::new(2).unwrap());
    let entry = AnalysisPoint::new(0x1000);
    let policy = Policy {
        writable: &[ByteSpan::new(0x2000, 8).unwrap()],
        protected: &[ByteSpan::new(0x2004, 1).unwrap()],
        ..Policy::default()
    };
    let verify = |inputs: &[_]| image.verify(entry, &[base, gqr], inputs, &policy);

    for (kind, bytes) in [(4, 2), (5, 4)] {
        let a = verify(&[(base, 0x2004), (gqr, kind)]).unwrap();
        assert_eq!(
            a.memory_operands(0).unwrap()[0].bytes,
            Ok(ByteSpan::new(0x2000, bytes).unwrap())
        );
    }
    // A float pair reaches the protected fifth byte.
    assert!(matches!(
        verify(&[(base, 0x2004), (gqr, 0)]),
        Err(ImageError::Memory(Violation::Operand {
            reason: Reason::Protected {
                address: 0x2004,
                ..
            },
            ..
        }))
    ));
    assert!(matches!(
        verify(&[(base, 0x2004)]),
        Err(ImageError::Memory(Violation::Operand {
            reason: Reason::Address(Error::Unresolved),
            ..
        }))
    ));
}
