//! Z80 search inside a two-byte field. Only a match before the end
//! permits writing the next byte. No value of the searched data is assumed.
use program_analysis::{ByteSpan, RegisterAnalysis, memory::Policy};
use z80::{
    ByteRegister::{B, C, H, L},
    Location::ByteRegister as R,
    Z80,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let decode = |bytes: &[u8]| z80::decode_bytes(bytes).unwrap().into_instruction();
    let code = [
        (0, decode(&[0xed, 0xb1])), // CPIR
        (2, decode(&[0xe2, 6, 0])), // JP PO,done when BC is exhausted
        (5, decode(&[0x77])),       // LD (HL),A
        (6, decode(&[0])),          // done
    ];
    let regs = [B, C, H, L].map(R);
    let start = |n| {
        RegisterAnalysis::<Z80>::analyze_with_inputs(
            &code,
            0,
            &regs,
            &[(R(B), 0), (R(C), n), (R(H), 0x80), (R(L), 0)],
        )
    };
    let policy = Policy {
        readable: &[ByteSpan::new(0x8000, 3).unwrap()],
        writable: &[ByteSpan::new(0x8001, 1).unwrap()],
        protected: &[],
    };
    // Count-only propagation also has HL=8002h at the store.
    assert!(start(2)?.with_repeats()?.verify_memory(&policy).is_err());
    let result = start(2)?.with_guarded_repeats()?;
    assert_eq!(result.blocks(0).unwrap()[0].lengths(), 1..=2);
    assert_eq!(result.values_before(2, &R(L)), Some(vec![1]));
    result.verify_memory(&policy)?;
    result.certificate().check(result.ordinary(), &policy)?;

    // A match on byte two can now leave a third byte to overwrite.
    let longer = start(3)?.with_guarded_repeats()?;
    assert_eq!(longer.values_before(2, &R(L)), Some(vec![1, 2]));
    assert!(longer.verify_memory(&policy).is_err());
    assert!(
        longer
            .certificate()
            .check(longer.ordinary(), &policy)
            .is_err()
    );
    Ok(())
}
