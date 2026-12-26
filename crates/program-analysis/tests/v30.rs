// NEC V Series U11301E, Table 2-6 and Appendix A.1, MOV, XCH, CVTBW, CVTWL.
// The ModR/M register order here is the manual's, independent of the alias API.
use program_analysis::RegisterAnalysis;
use v30::{
    AnalysisPoint, CodeLocation, InterruptState,
    Location::{self, Register8 as Byte, Register16 as Word},
    Register8 as B, Register16 as W, V30,
};

const BYTES: [v30::Register8; 8] = [B::AL, B::CL, B::DL, B::BL, B::AH, B::CH, B::DH, B::BH];
const WORDS: [v30::Register16; 4] = [W::AX, W::CX, W::DX, W::BX];

fn facts(bytes: &[u8], selected: &[Location]) -> RegisterAnalysis<V30> {
    let pc = |off| CodeLocation { seg: 2, off };
    let mut code = Vec::new();
    let mut off = 0;
    while off < bytes.len() {
        let op = v30::decode_bytes(&bytes[off..]).unwrap();
        code.push((pc(off as u16), op.instruction));
        off += op.byte_len;
    }
    RegisterAnalysis::analyze(
        &code,
        AnalysisPoint::new(pc(0), InterruptState::Enabled),
        selected,
    )
    .unwrap()
}

#[test]
fn byte_moves_and_exchanges_observe_both_sources_before_either_write() {
    let mut inputs = Vec::new();
    let mut selected = Vec::new();
    let bytes = [0x34, 0x78, 0xbc, 0xf0, 0x12, 0x56, 0x9a, 0xde];
    for (i, r) in WORDS.iter().enumerate() {
        inputs.extend([0xb8 + i as u8, bytes[i], bytes[i + 4]]);
        selected.push(Word(*r));
    }
    selected.extend(BYTES.map(Byte));
    for opcode in [0x88, 0x86] {
        for src in 0..8 {
            for dst in 0..8 {
                let mut expected = bytes;
                expected[dst] = bytes[src];
                if opcode == 0x86 {
                    expected[src] = bytes[dst];
                }
                let mut code = inputs.clone();
                code.extend([opcode, 0xc0 | ((src * 8 + dst) as u8), 0x90]);
                let f = facts(&code, &selected);
                for (i, r) in BYTES.iter().enumerate() {
                    assert_eq!(
                        f.before(4, &Byte(*r)).unwrap().constant,
                        Some(bytes[i].into())
                    );
                    assert_eq!(
                        f.before(5, &Byte(*r)).unwrap().constant,
                        Some(expected[i].into())
                    );
                }
                for (i, r) in WORDS.iter().enumerate() {
                    let word = u16::from_le_bytes([expected[i], expected[i + 4]]);
                    assert_eq!(
                        f.before(5, &Word(*r)).unwrap().constant,
                        Some(word.into()),
                        "opcode={opcode:x}, src={src}, dst={dst}, word={r:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn sign_extension_uses_the_old_sign_bit_and_defines_the_entire_destination() {
    for byte in 0..=255u8 {
        let f = facts(
            &[0xb0, byte, 0x98, 0x99, 0x90],
            &[Byte(B::AL), Word(W::AX), Word(W::DX), Byte(B::DH)],
        );
        let extended = byte as i8 as i32 as u32;
        assert_eq!(
            f.before(2, &Word(W::AX)).unwrap().constant,
            Some(extended & 0xffff)
        );
        assert_eq!(
            f.before(3, &Word(W::DX)).unwrap().constant,
            Some(extended >> 16)
        );
        assert_eq!(
            f.before(3, &Byte(B::DH)).unwrap().constant,
            Some(extended >> 24)
        );
    }
}

#[test]
fn both_bytes_are_needed_and_an_unknown_source_invalidates_only_its_byte() {
    // MOV AH,$12 / MOV AL,$34 / MOV CX,AX / MOV AH,[BX]
    let f = facts(
        &[0xb4, 0x12, 0xb0, 0x34, 0x89, 0xc1, 0x8a, 0x27, 0x90],
        &[Byte(B::AL), Byte(B::AH), Word(W::AX), Word(W::CX)],
    );
    assert_eq!(f.before(1, &Word(W::AX)).unwrap().constant, None);
    assert_eq!(f.before(2, &Word(W::AX)).unwrap().constant, Some(0x1234));
    assert_eq!(f.before(4, &Word(W::CX)).unwrap().constant, Some(0x1234));
    assert_eq!(f.before(4, &Word(W::AX)).unwrap().constant, None);
    assert_eq!(f.before(4, &Byte(B::AH)).unwrap().constant, None);
    assert_eq!(f.before(4, &Byte(B::AL)).unwrap().constant, Some(0x34));
}

#[test]
fn a_join_can_preserve_a_common_byte_after_different_word_writes() {
    // JZ second / MOV AX,$1234 / JMP join / second: MOV AX,$1278 / join: MOV AL,$56
    let f = facts(
        &[
            0x74, 5, 0xb8, 0x34, 0x12, 0xeb, 3, 0xb8, 0x78, 0x12, 0xb0, 0x56, 0x90,
        ],
        &[Byte(B::AL), Byte(B::AH), Word(W::AX)],
    );
    let join = (0..6)
        .find(|&i| f.graph().input_index(i) == Some(4))
        .unwrap();
    assert_eq!(f.before(join, &Word(W::AX)).unwrap().constant, None);
    assert_eq!(f.before(join, &Byte(B::AH)).unwrap().constant, Some(0x12));
    assert_eq!(f.after(join, &Word(W::AX)).unwrap().constant, Some(0x1256));
}
