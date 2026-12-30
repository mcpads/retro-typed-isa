//! Two rows reach one routine. JMP samples R2 before MOV #7,R2.
use program_analysis::{
    ByteSpan,
    RegisterValue::Constant,
    calls::{Contract, storage::StackPlacement},
    dispatch::{Arm, ArmContract, SuperhTable, verify_sh2_calls, verify_sh4_calls},
    memory::{Policy, StorageWindow},
};
use sh2::{Location::Register as Reg, Register as R};

fn placed<I>(pc: u32, words: &[u16], decode: impl Fn(u16) -> I) -> Vec<(u32, I)> {
    words
        .iter()
        .enumerate()
        .map(|(i, &w)| (pc + 2 * i as u32, decode(w)))
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Establish R0 in 0..=1 and R3 = 0x2000 at the sole prefix entry.
    let prefix = [0x4008, 0x023e, 0x422b, 0xe207];
    let root = [0x4f22, 0xb07d, 0x6423, 0x4f26, 0x000b, 0x0009];
    let leaf = [0x000b, 0xe1ff];
    let placement = StackPlacement {
        sp: 0x8000,
        allocation: ByteSpan::new(0x7ffc, 4).unwrap(),
        windows: &[StorageWindow {
            logical: ByteSpan::ALL,
            space: 0,
            offset: 0,
        }],
        protected: &[],
    };
    let readable = [ByteSpan::new(0x2000, 8).unwrap()];
    let memory = Policy {
        readable: &readable,
        ..Default::default()
    };
    let decode = |word| sh2::decode_word(word).unwrap();
    // The routine saves PR, calls 0x3100 with MOV R2,R4 in its BSR
    // slot, restores PR and returns. The callee sets R1 in its RTS slot.
    let returns = [(Reg(R::R1), Constant(u32::MAX))];
    let proof = verify_sh2_calls(
        &placed(0x1000, &prefix, decode),
        SuperhTable {
            base_register: R::R3,
            base: 0x2000,
            bytes: &[0, 0, 0x30, 0, 0, 0, 0x30, 0],
            destinations: &[0x3000; 2],
        },
        &[
            Arm {
                entry: 0x3000,
                code: &placed(0x3000, &root, decode),
                contract: Contract {
                    requires: &[(Reg(R::R2), 7..=7)],
                    returns: &returns,
                    ..Default::default()
                },
            },
            Arm {
                entry: 0x3100,
                code: &placed(0x3100, &leaf, decode),
                contract: Contract {
                    requires: &[(Reg(R::R4), 7..=7)],
                    returns: &returns,
                    ..Default::default()
                },
            },
        ],
        &ArmContract {
            alignment: 4,
            stack_limit: 4,
            placement,
            memory,
            preserves: &[],
            returns: &[(Reg(R::R1), u32::MAX)],
        },
    )?;
    assert_eq!(proof.destination(1), Some(0x3000));
    assert_eq!(proof.arm_input(1, Reg(R::R2)), Some(7));
    assert_eq!(proof.arms().peak(), 4);

    // A little-endian SH-4 image uses an explicit primary-bank mode.
    // Both entries go directly to the leaf here.
    let mode = sh4::FpscrState::new(sh4::FpuPrecision::Single, sh4::FpuTransferSize::Single);
    let decode = |word| sh4::decode_word(word, mode).unwrap();
    let proof = verify_sh4_calls(
        &placed(0x1000, &prefix, decode),
        mode,
        SuperhTable {
            base_register: sh4::Register::R3,
            base: 0x2000,
            bytes: &[0, 0x31, 0, 0, 0, 0x31, 0, 0],
            destinations: &[0x3100; 2],
        },
        &[Arm {
            entry: 0x3100,
            code: &placed(0x3100, &leaf, decode),
            contract: Contract::default(),
        }],
        &ArmContract {
            alignment: 4,
            stack_limit: 0,
            placement,
            memory,
            preserves: &[],
            returns: &[],
        },
    )?;
    assert_eq!(proof.arms().roots(), &[0x3100]);
    assert_eq!(proof.arms().peak(), 0);
    Ok(())
}
