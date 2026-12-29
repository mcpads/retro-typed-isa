//! At one shared destination, check the store that only BEQL can annul.
use allegrex::{
    Allegrex, AnalysisPoint, GeneralRegister as R, Location::GeneralRegister as G, VfpuPrefixState,
    decode_word,
};
use program_analysis::{ByteSpan, RegisterAnalysis, memory::Policy};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let entry = AnalysisPoint::new(0, VfpuPrefixState::inactive());
    let policy = Policy {
        writable: &[ByteSpan::new(0x100, 4).unwrap()],
        protected: &[ByteSpan::new(0x103, 1).unwrap()],
        ..Policy::default()
    };
    for branch in [0x5080_0001, 0x1080_0001] {
        // BEQL or BEQ a0,zero,8 / SW t0,0(a1) / NOP
        let code = [(0, branch), (4, 0xaca8_0000), (8, 0)]
            .map(|(pc, w)| (pc, decode_word(w, pc).unwrap()));
        let regs = [G(R::A0), G(R::A1)];
        for a0 in [None, Some(0), Some(1)] {
            let mut inputs = vec![(G(R::A1), 0x100)];
            if let Some(n) = a0 {
                inputs.push((G(R::A0), n));
            }
            let base =
                RegisterAnalysis::<Allegrex>::analyze_with_inputs(&code, entry, &regs, &inputs)?;
            let g = base.guarded();
            let annulled = branch == 0x5080_0001 && a0 == Some(1);
            assert_eq!(g.verify_memory(&policy).is_ok(), annulled);
            assert_eq!(g.certificate().check(&base, &policy).is_ok(), annulled);
        }
    }
    Ok(())
}
