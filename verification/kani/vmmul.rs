//! Sony VFPU Instruction Manual pp. 211, 213, 215. Derive the
//! operand and the second byte separately from the bank, orientation
//! and the three position bits. The other two registers are arbitrary.
use allegrex::{
    Instruction, MatrixRegister, VectorSize, VfpuForm, VfpuInstruction, VfpuOperands, VfpuOperation,
};

fn check(size: VectorSize, d_flag: u8, s_flag: u8) {
    let vd = kani::any::<u8>() & 127;
    let vt = kani::any::<u8>() & 127;
    let bank = kani::any::<u8>() & 7;
    let lo = u8::from(kani::any::<bool>());
    let hi = u8::from(kani::any::<bool>());
    let line = 2 * hi + lo;
    let start: bool = kani::any();
    let transposed: bool = kani::any();
    let slot = 64 * u8::from(start) + 4 * bank + line;
    let left = slot + if transposed { 32 } else { 0 };
    let fsl = u8::from(start);
    let wire = if size == VectorSize::Triple {
        lo * 64 + 2 * hi + fsl
    } else {
        hi * 64 + 2 * fsl + lo
    };
    let vs = wire + 4 * bank + if transposed { 0 } else { 32 };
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
