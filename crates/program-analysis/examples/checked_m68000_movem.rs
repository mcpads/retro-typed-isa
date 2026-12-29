//! MOVEM.L D0/A2/A7,-(A7) / MOVEQ #1,D0 / MOVEM.L (A7)+,D0/A2/A7 / RTS.
use m68000::{
    AddressRegister::{A2, A7},
    AnalysisPoint, CodeLocation,
    DataRegister::D0,
    Location, Mc68000, PrivilegeMode, Register,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    frames::{Contract, m68000::verify},
    memory::{Policy, m68000::Value},
};

fn main() {
    let at = AnalysisPoint::new(CodeLocation::new(0x1000), PrivilegeMode::User);
    let sp = Location::AddressRegister(at.address_register(A7));
    let words = [0x48e7u16, 0x8021, 0x7001, 0x4cdf, 0x8401, 0x4e75];
    let bytes: Vec<_> = words.into_iter().flat_map(u16::to_be_bytes).collect();
    let code: Vec<_> = m68000::verify_placed_program(&bytes, at.location)
        .unwrap()
        .into_iter()
        .map(|v| (v.location, v.instruction))
        .collect();
    let analysis =
        RegisterAnalysis::<Mc68000>::analyze_with_inputs(&code, at, &[sp], &[(sp, 0x9000)])
            .unwrap();
    // Include the incoming RTS record in the readable range only.
    analysis
        .verify_memory(&Policy {
            readable: &[ByteSpan::new(0x8ff4, 16).unwrap()],
            writable: &[ByteSpan::new(0x8ff4, 12).unwrap()],
            ..Policy::default()
        })
        .unwrap();

    let save = analysis.movem(0).unwrap();
    let restore = analysis.movem(2).unwrap();
    assert_eq!(save.transfers[0].register, sp);
    assert_eq!(save.transfers[0].value, Value::Store(Some(0x9000)));
    assert_eq!(restore.transfers[2].value, Value::Discard);
    assert_eq!(restore.update.unwrap().after, Some(0x9000));
    for (a, b) in save.transfers.iter().zip(restore.transfers.iter().rev()) {
        assert_eq!(
            (a.register, a.bytes.unwrap()),
            (b.register, b.bytes.unwrap())
        );
    }

    // Prove register preservation separately, including the MOVEQ overwrite.
    let proof = verify(
        &code,
        at,
        &Contract {
            alignment: 2,
            returns: (),
            preserves: &[Register::Data(D0), Register::Address(A2)],
            calls: &[],
        },
    )
    .unwrap();
    assert_eq!(proof.peak, 12);
}
