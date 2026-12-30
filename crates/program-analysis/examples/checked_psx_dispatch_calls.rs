//! A two-row table with a common non-leaf destination and a leaf fallback.
use program_analysis::{
    ByteSpan, RegisterValue,
    calls::{Contract, storage::StackPlacement},
    dispatch::{Arm, ArmContract, PsxTable},
    memory::{Policy, StorageWindow},
};
use psx_r3000a::{Instruction, Location::Gpr, Register as R, decode_word};

fn placed(base: u32, words: &[u32]) -> Vec<(u32, Instruction)> {
    words
        .iter()
        .enumerate()
        .map(|(i, &word)| {
            let pc = base + 4 * i as u32;
            (pc, decode_word(word, pc).unwrap())
        })
        .collect()
}

fn main() {
    // SLTIU / BEQ fallback with SLL in its slot / LW / NOP / JR / NOP.
    let table = PsxTable {
        code: &placed(
            0,
            &[
                0x2c88_0002,
                0x1100_001e,
                0x0004_4080,
                0x8d09_0100,
                0,
                0x0120_0008,
                0,
            ],
        ),
        base: 256,
        bytes: &[64, 0, 0, 0, 64, 0, 0, 0],
        expected: &[64, 64],
        fallback: 128,
    };
    // f(0) and f(1) save RA, call the helper with a1 = 1, restore RA
    // and release the frame. The NOP after LW covers the load delay.
    let common = placed(
        64,
        &[
            0x27bd_fff8,
            0xafbf_0004,
            0x0c00_0050,
            0x3405_0001,
            0x8fbf_0004,
            0,
            0x03e0_0008,
            0x27bd_0008,
        ],
    );
    // JR ra with ORI v0,zero,7 in the return slot.
    let leaf = [0x03e0_0008, 0x3402_0007];
    let result = Contract {
        returns: &[(Gpr(R::V0), RegisterValue::Constant(7))],
        ..Default::default()
    };
    let arms = [
        Arm {
            entry: 64,
            code: &common,
            contract: result,
        },
        Arm {
            entry: 128,
            code: &placed(128, &leaf),
            contract: result,
        },
        Arm {
            entry: 320,
            code: &placed(320, &leaf),
            contract: Contract {
                requires: &[(Gpr(R::A1), 1..=1)],
                ..result
            },
        },
    ];
    let contract = ArmContract {
        alignment: 8,
        stack_limit: 8,
        placement: StackPlacement {
            sp: 0x8000,
            allocation: ByteSpan::new(0x7ff8, 8).unwrap(),
            windows: &[StorageWindow {
                logical: ByteSpan::ALL,
                space: 0,
                offset: 0,
            }],
            protected: &[],
        },
        preserves: &[],
        returns: &[(Gpr(R::V0), 7)],
        memory: Policy {
            readable: &[ByteSpan::new(256, 8).unwrap()],
            ..Default::default()
        },
    };
    let calls = table.verify_calls(&[], &arms, &contract).unwrap();
    assert_eq!(calls.arms().peak(), 8);
    assert_eq!(calls.arms().roots(), &[64, 128]);
    assert_eq!(calls.paths().successors(76).unwrap(), &[320]);
    assert_eq!(calls.paths().successors(324).unwrap(), &[80]);
    assert_eq!(calls.paths().returns_to_caller(324), Some(false));
    assert_eq!(calls.paths().returns_to_caller(92), Some(true));
    assert!(
        table
            .verify_calls(
                &[],
                &arms,
                &ArmContract {
                    stack_limit: 7,
                    ..contract
                }
            )
            .is_err()
    );
}
