//! Check the decoded fields before encoding. A matching encoder and decoder
//! could otherwise agree on an incorrect register or immediate layout.
use allegrex::{
    Allegrex, AnalysisPoint, GeneralRegister as R, Location::GeneralRegister as G, VfpuPrefixState,
};
use program_analysis::RegisterAnalysis;
use psx_r3000a::{Location::Gpr, PsxR3000A, Register as P};

const PC: u32 = 0x1000;
const PSP: AnalysisPoint = AnalysisPoint::new(PC, VfpuPrefixState::inactive());

pub fn andi(imm: u16, word: u32, expected: Option<&[u32]>) {
    let ps1 = psx_r3000a::decode_word(word, PC).unwrap();
    assert_eq!(
        ps1,
        psx_r3000a::Instruction::Andi {
            rt: P::T0,
            rs: P::A0,
            immediate: imm,
        }
    );
    assert_eq!(psx_r3000a::encode_word(&ps1, PC), Ok(word));
    let analysis = RegisterAnalysis::<PsxR3000A>::analyze(&[(PC, ps1)], PC, &[Gpr(P::T0)]).unwrap();
    assert!(analysis.after(0, &Gpr(P::T0)).is_some());
    assert_eq!(
        analysis.values_after(0, &Gpr(P::T0)),
        expected,
        "PS1 {imm:#x}"
    );

    let psp = allegrex::decode_word(word, PC).unwrap();
    assert_eq!(
        psp,
        allegrex::Instruction::LogicalImmediate {
            operation: allegrex::LogicalImmediateOperation::And,
            destination: R::T0,
            source: R::A0,
            immediate: imm,
        }
    );
    assert_eq!(allegrex::encode_word(&psp, PC), Ok(word));
    let analysis = RegisterAnalysis::<Allegrex>::analyze(&[(PC, psp)], PSP, &[G(R::T0)]).unwrap();
    assert!(analysis.after(0, &G(R::T0)).is_some());
    assert_eq!(
        analysis.values_after(0, &G(R::T0)),
        expected,
        "PSP {imm:#x}"
    );
}

pub fn sh_and(imm: u8, word: u16, expected: Option<&[u32]>) {
    use sh4::{AnalysisPoint as At, FloatBank, GeneralRegisterBank as Bank, Sh4Pr0Sz0 as Cpu};

    let op = sh2::decode_word(word).unwrap();
    assert_eq!(op, sh2::Instruction::AndImm { imm });
    assert_eq!(sh2::encode_word(&op), Ok(word));
    let r = sh2::Location::Register(sh2::Register::R0);
    let a = RegisterAnalysis::<sh2::Sh2>::analyze(&[(PC, op)], PC, &[r]).unwrap();
    assert_eq!(a.values_after(0, &r), expected, "SH-2 {imm:#x}");

    for bank in [Bank::Primary, Bank::Banked] {
        let at = At::for_profile::<Cpu>(PC, bank, FloatBank::Primary);
        let op = sh4::decode_word(word, at.fpscr.unwrap()).unwrap();
        assert_eq!(op, sh4::Instruction::AndImm { imm });
        assert_eq!(sh4::encode_word(&op), Ok(word));
        let r = sh4::Location::General(at.general_register(sh4::Register::R0));
        let a = RegisterAnalysis::<Cpu>::analyze(&[(PC, op)], at, &[r]).unwrap();
        assert_eq!(a.values_after(0, &r), expected, "SH-4 {bank:?} {imm:#x}");
    }
}

pub fn join(left: u32, right: u32, expected: Option<&[u32]>) {
    // BEQ a2,zero,taken / NOP / J done / ANDI (slot) / taken: ANDI / done: NOP.
    // Both paths are admitted. Observe the join before the last instruction.
    let words = [
        (PC, 0x10c0_0003),
        (PC + 4, 0),
        (PC + 8, 0x0800_0405),
        (PC + 12, left),
        (PC + 16, right),
        (PC + 20, 0),
    ];
    let code = words.map(|(pc, w)| (pc, psx_r3000a::decode_word(w, pc).unwrap()));
    let a = RegisterAnalysis::<PsxR3000A>::analyze(&code, PC, &[Gpr(P::T0)]).unwrap();
    assert!(a.before(5, &Gpr(P::T0)).is_some());
    assert_eq!(
        a.values_before(5, &Gpr(P::T0)),
        expected,
        "PS1 {left:#x} {right:#x}"
    );
    let code = words.map(|(pc, w)| (pc, allegrex::decode_word(w, pc).unwrap()));
    let a = RegisterAnalysis::<Allegrex>::analyze(&code, PSP, &[G(R::T0)]).unwrap();
    assert!(a.before(5, &G(R::T0)).is_some());
    assert_eq!(
        a.values_before(5, &G(R::T0)),
        expected,
        "PSP {left:#x} {right:#x}"
    );
}
