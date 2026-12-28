//! MC68000 PRM §§2.4, 4 MOVE. Keep both extension streams symbolic.
//! The specified MOVE destination mode sits below its register field.
//! Big-endian source extensions precede the destination extensions.
use m68000::{
    AddressRegister::{self, *},
    EffectiveAddress as Ea, Immediate, Instruction, OperandSize as Size, decode_bytes,
    encode_bytes,
};

// Compare every byte explicitly so that CBMC need not unwind C memcmp.
// Unwinding assertions remain enabled for all library calls.
fn exact(got: &[u8], expected: &[u8]) {
    assert_eq!(got.len(), expected.len());
    macro_rules! compare {
        ($($i:literal),+) => { $(assert_eq!(got[$i], expected[$i]);)+ };
    }
    assert!(matches!(got.len(), 6 | 10));
    compare!(0, 1, 2, 3, 4, 5);
    if got.len() == 10 {
        compare!(6, 7, 8, 9);
    }
}

fn compare<const READ: bool>(bytes: &[u8], size: Size, source: Ea, destination: Ea) {
    let ins = Instruction::Move {
        size,
        source,
        destination,
    };
    if READ {
        let decoded = decode_bytes(bytes).unwrap();
        assert!(decoded.instruction == ins);
        assert_eq!(decoded.byte_len, bytes.len());
    } else {
        exact(encode_bytes(&ins).unwrap().as_slice(), bytes);
    }
}

fn absolute_pair<const READ: bool>() {
    let input: u32 = kani::any();
    let output: u32 = kani::any();
    let [a, b, c, d] = input.to_be_bytes();
    let [e, f, g, h] = output.to_be_bytes();
    // MOVE.L (xxx).L,(xxx).L  00 10 001 111 111 001
    compare::<READ>(
        &[0x23, 0xf9, a, b, c, d, e, f, g, h],
        Size::Long,
        Ea::AbsoluteLong(input),
        Ea::AbsoluteLong(output),
    );
}

fn immediate_to_long<const READ: bool>() {
    let input: u32 = kani::any();
    let output: u32 = kani::any();
    let [a, b, c, d] = input.to_be_bytes();
    let [e, f, g, h] = output.to_be_bytes();
    compare::<READ>(
        &[0x23, 0xfc, a, b, c, d, e, f, g, h],
        Size::Long,
        Ea::Immediate(Immediate::Long(input)),
        Ea::AbsoluteLong(output),
    );
}

#[kani::proof]
#[kani::unwind(2)]
fn encode_signed_offsets() {
    let input: i16 = kani::any();
    let output: i16 = kani::any();
    let reg = kani::any::<u8>() & 7;
    let [a, b] = input.to_be_bytes();
    let [c, d] = output.to_be_bytes();
    // MOVE.W (d16,PC),(d16,An)
    compare::<false>(
        &[0x31 + 2 * reg, 0x7a, a, b, c, d],
        Size::Word,
        Ea::ProgramCounterDisplacement(input),
        Ea::AddressDisplacement {
            register: [A0, A1, A2, A3, A4, A5, A6, A7][usize::from(reg)],
            displacement: output,
        },
    );
}

#[kani::proof]
#[kani::unwind(2)]
fn decode_absolute_pair() {
    absolute_pair::<true>();
}

#[kani::proof]
#[kani::unwind(2)]
fn encode_absolute_pair() {
    absolute_pair::<false>();
}

#[kani::proof]
#[kani::unwind(2)]
fn decode_immediate_to_long() {
    immediate_to_long::<true>();
}

#[kani::proof]
#[kani::unwind(2)]
fn encode_immediate_to_long() {
    immediate_to_long::<false>();
}

// Split the destination field into its eight documented encodings.
fn check(high: u8, register: AddressRegister) {
    let source: i16 = kani::any();
    let destination: i16 = kani::any();
    let [a, b] = source.to_be_bytes();
    let [c, d] = destination.to_be_bytes();
    let raw = [high, 0x7a, a, b, c, d];
    let expected = Instruction::Move {
        size: Size::Word,
        source: Ea::ProgramCounterDisplacement(source),
        destination: Ea::AddressDisplacement {
            register,
            displacement: destination,
        },
    };
    let decoded = decode_bytes(&raw).unwrap();
    assert_eq!(decoded.byte_len, 6);
    assert!(decoded.instruction == expected);
}
macro_rules! register {
    ($name:ident, $hi:literal, $reg:ident) => {
        #[kani::proof]
        #[kani::unwind(2)]
        fn $name() {
            check($hi, $reg);
        }
    };
}
register!(pc_to_a0, 0x31, A0);
register!(pc_to_a1, 0x33, A1);
register!(pc_to_a2, 0x35, A2);
register!(pc_to_a3, 0x37, A3);
register!(pc_to_a4, 0x39, A4);
register!(pc_to_a5, 0x3b, A5);
register!(pc_to_a6, 0x3d, A6);
register!(pc_to_a7, 0x3f, A7);
