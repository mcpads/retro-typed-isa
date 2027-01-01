//! Match the PS1 and EE transfer diagrams in Proofs.MipsControl.
use super::Rows;
use typed_isa_core::{AccessKind::Write, AccessOccurrence::Always, StaticSemantics};

pub(super) fn transfers(rows: &mut Rows) {
    for t in 0..32u8 {
        for d in 0..32u8 {
            for write in [false, true] {
                ps1(rows, t, d, write);
                for interlock in [false, true] {
                    vu(rows, t, d, write, interlock);
                }
            }
        }
    }
    for word in [0x0c, 0x0d] {
        trap(rows, word);
    }
}

fn ps1(rows: &mut Rows, t: u8, rd: u8, write: bool) {
    use psx_r3000a::{Instruction as I, Location, PsxR3000A, Register, decode_word, encode_word};
    let input = [u32::from(t), u32::from(rd), u32::from(write)];
    let [word, trap, present, reads, writes]: [u32; 5] =
        rows.expected("ps1-cop0", &input).try_into().unwrap();
    let rt = Register::new(t).unwrap();
    let typed = if write {
        I::Mtc0 { rt, rd }
    } else {
        I::Mfc0 { rt, rd }
    };
    let encoded = encode_word(&typed, 0);
    let raw = decode_word(word, 0);
    let facts = PsxR3000A::semantics(&typed, &0);
    assert_eq!(
        typed.written_gpr(),
        (!write && t != 0 && present == 1).then_some(rt),
        "{input:?}"
    );
    if trap == 1 {
        assert!(
            raw.is_err() && encoded.is_err() && facts.is_err(),
            "{input:?}"
        );
        return;
    }
    assert_eq!(encoded.unwrap(), word, "{input:?}");
    assert_eq!(raw.unwrap(), typed, "{input:?}");
    let mut actual = [0; 2];
    for access in facts.unwrap().location_accesses {
        if let Location::Cop0(reg) = access.location {
            assert_eq!(reg.index(), rd, "{input:?}");
            assert_eq!(access.occurrence, Always, "{input:?}");
            actual[usize::from(access.kind == Write)] += 1;
        }
    }
    assert_eq!(actual, [reads, writes], "{input:?}");
}

fn trap(rows: &mut Rows, word: u32) {
    use psx_r3000a::{Location, PsxR3000A};
    let (_, facts) = PsxR3000A::decode_with_semantics(&word.to_le_bytes(), &0xbfc0_0004).unwrap();
    let mut actual = [0; 4];
    for a in facts.location_accesses {
        let Location::Cop0(r) = a.location else {
            continue;
        };
        match r.index() {
            13 => {
                assert_eq!(a.occurrence, Always);
                actual[usize::from(a.kind == Write)] += 1;
            }
            6 => {
                assert_eq!(a.kind, Write);
                actual[2] += 1;
                actual[3] += u32::from(a.occurrence == Always);
            }
            14 => {}
            _ => panic!("unexpected trap register {r:?}"),
        }
    }
    rows.check("ps1-trap", &[word], actual);
}

fn vu(rows: &mut Rows, t: u8, d: u8, write: bool, wait: bool) {
    use r5900::{
        GeneralRegister, Instruction,
        InstructionForm::{Cfc2, Ctc2},
        Operands, VectorControlRegister, VectorInterlock, decode_word, encode_word,
    };
    let input = [
        u32::from(t),
        u32::from(d),
        u32::from(write),
        u32::from(wait),
    ];
    let [word, valid]: [u32; 2] = rows.expected("ee-vu0", &input).try_into().unwrap();
    let typed = VectorControlRegister::new(d).and_then(|control| {
        Instruction::new(
            if write { Ctc2 } else { Cfc2 },
            Operands::VectorControlTransfer {
                general: GeneralRegister::new(t).unwrap(),
                control,
                interlock: if wait {
                    VectorInterlock::With
                } else {
                    VectorInterlock::Without
                },
            },
        )
        .ok()
    });
    let decoded = decode_word(word, 0);
    if valid == 1 {
        let expected = typed.unwrap_or_else(|| panic!("{input:?}"));
        assert_eq!(encode_word(&expected, 0).unwrap(), word, "{input:?}");
        assert_eq!(decoded.unwrap(), expected, "{input:?}");
    } else {
        assert!(typed.is_none() && decoded.is_err(), "{input:?}");
    }
}
