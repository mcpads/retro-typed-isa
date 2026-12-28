//! Sony, VFPU Instruction Manual, pp. 211, 213, 215. The VS field
//! holds the transpose, including the start position in the block.
//! https://github.com/Decompollaborate/rabbitizer/files/11356335/VFPU-Instruction_Manual-English.pdf#page=211
use allegrex::{
    Allegrex, AnalysisPoint, Instruction, Location, MatrixRegister, VectorRegister,
    VectorSize::{self, *},
    VfpuForm, VfpuInstruction, VfpuOperands, VfpuOperation, VfpuPrefixState, decode_word,
    encode_word,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    StaticSemantics,
    StorageRelation::{Disjoint, Overlapping},
};

const PC: u32 = 0x0880_0000;

fn multiply(size: VectorSize, left: u8) -> Instruction {
    let form = VfpuForm::new(VfpuOperation::MatrixMultiply, Some(size)).unwrap();
    Instruction::Vfpu(
        VfpuInstruction::new(
            form,
            VfpuOperands::ThreeMatrices {
                destination: MatrixRegister::new(4).unwrap(), // M100
                left: MatrixRegister::new(left).unwrap(),
                right: MatrixRegister::new(8).unwrap(), // M200
            },
        )
        .unwrap(),
    )
}

#[test]
fn vmmul_transposes_off_diagonal_sources() {
    // VMMUL.<size> M100, <VS>, M200. Neither operand comes from the
    // codec. Diagonal submatrices alone cannot detect a row/column swap.
    for (size, left, word) in [
        (Pair, 0x02, 0xf008_6084),   // M020
        (Pair, 0x40, 0xf008_2284),   // M002
        (Pair, 0x60, 0xf008_0284),   // E020
        (Pair, 0x22, 0xf008_4084),   // E002
        (Triple, 0x01, 0xf008_e004), // M010
        (Triple, 0x40, 0xf008_a104), // M001
        (Triple, 0x60, 0xf008_8104), // E010
        (Triple, 0x21, 0xf008_c004), // E001
        (Quad, 0, 0xf008_a084),      // M000
        (Quad, 0x20, 0xf008_8084),   // E000
    ] {
        let insn = multiply(size, left);
        let encoded = encode_word(&insn, PC).unwrap();
        let decoded = decode_word(word, PC).unwrap();
        assert_eq!(encoded, word, "{size:?} left={left:#04x}");
        assert_eq!(decoded, insn, "{size:?} word={word:#010x}");
    }
}

#[test]
fn vmmul_fields_are_sized_and_keep_the_original_cells() {
    // Sony VFPU User's Manual §2.3.3. Map the register numbers for M and E
    // independently from the two coordinates in the name.
    for bank in 0..8 {
        for (size, starts) in [(Pair, &[0, 2][..]), (Triple, &[0, 1]), (Quad, &[0][..])] {
            for (r, &row) in starts.iter().enumerate() {
                for (c, &col) in starts.iter().enumerate() {
                    let m = MatrixRegister::new(bank * 4 + col + 64 * r as u8).unwrap();
                    let e = MatrixRegister::new(32 + bank * 4 + row + 64 * c as u8).unwrap();
                    assert_eq!(m.vmmul_transpose(size), Some(e));
                    assert_eq!(e.vmmul_transpose(size), Some(m));
                    assert_eq!(m.vmmul_transpose(Single), None);
                    let view = |register| Location::VfpuMatrix { register, size };
                    assert_eq!(
                        Allegrex::storage_relation(&view(m), &view(e)),
                        typed_isa_core::StorageRelation::Same,
                    );
                }
            }
        }
    }
}

#[test]
fn vmmul_reads_the_encoded_matrix_cells() {
    let at = AnalysisPoint::new(PC, VfpuPrefixState::inactive());
    // Name the scalar cells by their S-register numbers independently
    // of both the syntax conversion and the storage overlap algorithm.
    for (word, register, cells) in [
        (0xf008_2284, 0x22, &[64, 65, 96, 97][..]), // E002.p
        (0xf008_6084, 0x60, &[2, 3, 34, 35]),       // E020.p
        (0xf008_a104, 0x21, &[32, 33, 34, 64, 65, 66, 96, 97, 98]), // E001.t
        (0xf008_e004, 0x60, &[1, 2, 3, 33, 34, 35, 65, 66, 67]), // E010.t
    ] {
        let insn = decode_word(word, PC).unwrap();
        let facts = Allegrex::semantics(&insn, &at).unwrap();
        let mut found = Vec::new();
        for access in facts.location_accesses {
            let Location::VfpuMatrix { register: r, .. } = access.location else {
                continue;
            };
            assert_eq!(access.occurrence, Always);
            found.push((access.kind, r.index()));
            if r.index() != register {
                continue;
            }
            for id in 0..128 {
                let scalar = Location::VfpuVector {
                    register: VectorRegister::new(id).unwrap(),
                    size: Single,
                };
                let expected = if cells.contains(&id) {
                    Overlapping
                } else {
                    Disjoint
                };
                assert_eq!(
                    Allegrex::storage_relation(&access.location, &scalar),
                    expected,
                    "{word:08x} scalar={id}"
                );
            }
        }
        assert_eq!(found.len(), 3);
        for expected in [(Read, register), (Read, 8), (Write, 4)] {
            assert!(found.contains(&expected), "{word:08x} {found:?}");
        }
    }
}
