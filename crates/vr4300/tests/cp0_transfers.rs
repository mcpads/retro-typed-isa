//! NEC U10504EJ7V0UM00 §§5.4, 6.3 and pp. 419–420. FR changes
//! FPU storage, not CP0. The 64-bit formats are Figs. 5-10, 6-1,
//! 6-2, 6-8, 6-10 and 6-13. Width is independent of writable bits.
use typed_isa_core::{AccessKind::*, AccessOccurrence::Always, StaticSemantics};
use vr4300::{
    AnalysisPoint, Assembler, AssemblerError,
    Cp0Register::{self, *},
    GeneralRegister, Instruction, Location, StatusFr, Vr4300Fr0, Vr4300Fr1, decode_word,
    encode_word,
};

const REGISTERS: [(u32, Cp0Register); 25] = [
    (0, Index),
    (1, Random),
    (2, EntryLo0),
    (3, EntryLo1),
    (4, Context),
    (5, PageMask),
    (6, Wired),
    (8, BadVirtualAddress),
    (9, Count),
    (10, EntryHi),
    (11, Compare),
    (12, Status),
    (13, Cause),
    (14, ExceptionProgramCounter),
    (15, ProcessorRevision),
    (16, Config),
    (17, LoadLinkedAddress),
    (18, WatchLo),
    (19, WatchHi),
    (20, ExtendedContext),
    (26, ParityError),
    (27, CacheError),
    (28, TagLo),
    (29, TagHi),
    (30, ErrorExceptionProgramCounter),
];

#[test]
fn cp0_transfers_match_register_width_and_implicit_writes() {
    let mut missing_width_errors = 0;
    let mut wrong_effects = [0usize; 32];
    for fr in [StatusFr::Zero, StatusFr::One] {
        for (rd, register) in REGISTERS {
            for rt in 0..32u32 {
                let general = GeneralRegister::new(rt as u8).unwrap();
                for (op, doubleword, write) in [
                    (0x4000_0000, false, false),
                    (0x4020_0000, true, false),
                    (0x4080_0000, false, true),
                    (0x40a0_0000, true, true),
                ] {
                    let instruction = if write {
                        Instruction::MoveToCp0 {
                            doubleword,
                            source: general,
                            destination: register,
                        }
                    } else {
                        Instruction::MoveFromCp0 {
                            doubleword,
                            destination: general,
                            source: register,
                        }
                    };
                    let word = op | rt << 16 | rd << 11;
                    assert_eq!(encode_word(&instruction, 0, fr), Ok(word));
                    assert_eq!(decode_word(word, 0, fr), Ok(instruction));
                    let at = AnalysisPoint::new(0);
                    let result = match fr {
                        StatusFr::Zero => Vr4300Fr0::semantics(&instruction, &at),
                        StatusFr::One => Vr4300Fr1::semantics(&instruction, &at),
                    };
                    if doubleword && !matches!(rd, 2 | 3 | 4 | 8 | 10 | 14 | 20 | 30) {
                        missing_width_errors += usize::from(
                            !matches!(result,Err(vr4300::SemanticError::UndefinedCp0Doubleword {register: r}) if r==register),
                        );
                        continue;
                    }
                    let facts = result.unwrap();
                    let expected = match (write, rd) {
                        (false, _) => vec![(Read, register)],
                        (true, 1 | 8 | 15 | 27) => vec![],
                        (true, 6) => vec![(Write, Wired), (Write, Random)],
                        // NEC §§6.3.1, 6.3.4, 6.3.6 and 6.3.9. Compare
                        // clears IP7, Cause software writes replace IP1:0,
                        // and (X)Context retains the hardware TLB fields.
                        (true, 11) => vec![(Write, Compare), (Read, Cause), (Write, Cause)],
                        (true, 4 | 13 | 20) => vec![(Read, register), (Write, register)],
                        (true, _) => vec![(Write, register)],
                    };
                    let mut actual = vec![];
                    let mut gprs = 0;
                    for access in facts.location_accesses {
                        assert_eq!(access.occurrence, Always);
                        match access.location {
                            Location::Cp0(control) => actual.push((access.kind, control)),
                            Location::GeneralRegister(r) => {
                                assert_eq!(r, general);
                                assert_eq!(access.kind, if write { Read } else { Write });
                                gprs += 1;
                            }
                            other => panic!("{word:08x} unexpected access to {other:?}"),
                        }
                    }
                    assert_eq!(gprs, usize::from(rt != 0), "{fr:?} {word:08x}");
                    wrong_effects[rd as usize] += usize::from(
                        actual.len() != expected.len()
                            || expected.iter().any(|item| !actual.contains(item)),
                    );
                }
            }
        }
    }
    assert_eq!((missing_width_errors, wrong_effects), (0, [0; 32]));
}

#[test]
fn checked_assembly_refuses_doubleword_status_transfers() {
    for fr in [StatusFr::Zero, StatusFr::One] {
        for word in [0x4021_6000, 0x40a1_6000] {
            let mut program = Assembler::new();
            program.emit(decode_word(word, 0, fr).unwrap());
            assert!(matches!(
                program.assemble(0, fr),
                Err(AssemblerError::Semantics(
                    vr4300::SemanticError::UndefinedCp0Doubleword { register: Status }
                ))
            ));
        }
    }
}
