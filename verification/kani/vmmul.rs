//! YAPSPD pp. 42–43 and p. 48 note 1. Derive byte positions from the
//! printed matrix selector, including bit 6 (submatrix start). These
//! properties concern the encoded fields, independent of lane overlap.
use allegrex::{
    Instruction, MatrixRegister, VectorSize, VfpuForm, VfpuInstruction, VfpuOperands, VfpuOperation,
};

fn check(size: VectorSize, d_flag: u8, s_flag: u8) {
    let vd = kani::any::<u8>() & 127;
    let vt = kani::any::<u8>() & 127;
    let bank = kani::any::<u8>() & 7;
    let line = kani::any::<u8>() & 3;
    let start: bool = kani::any();
    let transposed: bool = kani::any();
    let slot = 64 * u8::from(start) + 4 * bank + line;
    let left = slot + if transposed { 32 } else { 0 };
    let vs = slot + if transposed { 0 } else { 32 };
    let form = VfpuForm::new(VfpuOperation::MatrixMultiply, Some(size)).unwrap();
    let op = VfpuInstruction::new(
        form,
        VfpuOperands::ThreeMatrices {
            destination: MatrixRegister::new(vd).unwrap(),
            left: MatrixRegister::new(left).unwrap(),
            right: MatrixRegister::new(vt).unwrap(),
        },
    )
    .unwrap();
    let raw = allegrex::encode_word(&Instruction::Vfpu(op), 0).unwrap();
    assert_eq!(raw.to_le_bytes(), [vd + d_flag, vs + s_flag, vt, 0xf0]);
}

#[kani::proof]
#[kani::unwind(5)]
fn vmmul_selectors() {
    check(VectorSize::Pair, 128, 0);
    check(VectorSize::Triple, 0, 128);
    check(VectorSize::Quad, 128, 128);
}
