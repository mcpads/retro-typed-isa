//! The same permitted byte store can be safe in one mapping and overwrite
//! the incoming RTS record in another. Both bodies have zero private depth.
use m68000::{AnalysisPoint, CodeLocation, PrivilegeMode, verify_placed_program};
use program_analysis::{
    ByteSpan,
    frames::{
        Contract, StackTarget,
        m68000::{MemoryError, MemoryPlacement, verify_leaf_with_memory},
    },
    memory::{Policy, StorageWindow},
};

fn main() {
    // MOVE.B #1,$5001.L / MOVE.W $6000.L,D0 / RTS.
    let bytes = [
        0x13, 0xfc, 0, 1, 0, 0, 0x50, 1, 0x30, 0x39, 0, 0, 0x60, 0, 0x4e, 0x75,
    ];
    let entry = AnalysisPoint::new(CodeLocation::new(0x1000), PrivilegeMode::Supervisor);
    let code: Vec<_> = verify_placed_program(&bytes, entry.location)
        .unwrap()
        .into_iter()
        .map(|i| (i.location, i.instruction))
        .collect();
    let contract = Contract {
        alignment: 2,
        preserves: &[],
        returns: (),
        calls: &[],
    };
    let window = |first, size, offset| StorageWindow {
        logical: ByteSpan::new(first, size).unwrap(),
        space: 0,
        offset,
    };
    let code_bytes = window(0x1000, 16, 0x1000);
    let data = window(0x6000, 2, 0x6000);
    let record = window(0x8000, 4, 0x8000);
    let check = |offset| {
        let output = window(0x5001, 1, offset);
        let policy = Policy {
            readable: &[data.logical],
            writable: &[output.logical],
            protected: &[],
        };
        let placement = MemoryPlacement {
            sp: 0x8000,
            area: record.logical,
            policy,
            windows: &[code_bytes, data, output, record],
        };
        verify_leaf_with_memory(&code, entry, &contract, &placement)
    };
    let proof = check(0x5001).unwrap();
    assert_eq!(proof.frame.peak, 0);
    assert_eq!(proof.stack.returned_sp, 0x8004);
    assert_eq!(proof.accesses.len(), 2);
    assert!(matches!(
        check(0x8003),
        Err(MemoryError::Alias {
            input: 0,
            address: 0x5001,
            other: 0x8003,
            target: StackTarget::Stack
        })
    ));
}
