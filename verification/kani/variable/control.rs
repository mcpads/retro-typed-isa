//! Toshiba CPU900H-9,46,91. Keep both opcode bytes concrete. Kani
//! checks every control selector at compact register 7, including holes.
//! The Lean/Rust stream crosses the same map with all eight registers.
#[path = "../../predicates/tlcs.rs"]
mod map;
use tlcs900h::{
    CurrentRegister, Instruction, OperandSize, RegisterEncoding, RegisterInstruction,
    RegisterOperation, Tlcs900H,
};
use typed_isa_core::TypedIsa;

fn ldc(primary: u8, size: OperandSize) {
    access(primary, size, true);
    access(primary, size, false);
}

fn access(primary: u8, size: OperandSize, to_control: bool) {
    let n = 7;
    let control_code: u8 = kani::any();
    let raw = [
        primary + n,
        if to_control { 0x2e } else { 0x2f },
        control_code,
    ];
    let expected = Instruction::Register(RegisterOperation {
        size,
        register: RegisterEncoding::Current(CurrentRegister::new(n).unwrap()),
        instruction: if to_control {
            RegisterInstruction::LoadControl { control_code }
        } else {
            RegisterInstruction::StoreControl { control_code }
        },
    });
    let decoded = Tlcs900H::decode_one(&raw, &0);
    let encoded = Tlcs900H::encode_one(&expected, &0);
    if map::control(size, control_code) {
        let decoded = decoded.unwrap();
        assert!(decoded.source().as_slice() == raw);
        assert!(*decoded.instruction() == expected);
        assert!(encoded.unwrap().as_slice() == raw);
    } else {
        assert!(decoded.is_err());
        assert!(encoded.is_err());
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn tlcs_ldc_byte() {
    ldc(0xc8, OperandSize::Byte);
}

#[kani::proof]
#[kani::unwind(6)]
fn tlcs_ldc_word() {
    ldc(0xd8, OperandSize::Word);
}

#[kani::proof]
#[kani::unwind(6)]
fn tlcs_ldc_long() {
    ldc(0xe8, OperandSize::Long);
}
