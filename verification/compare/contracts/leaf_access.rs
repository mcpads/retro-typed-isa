//! Check absolute byte, word and long transfers against a byte-key model.
//! Use one window per operand lane and overlapping protection intervals.
use super::Rows;
use m68000::{AnalysisPoint, CodeLocation, PrivilegeMode, Register, verify_placed_program};
use program_analysis::{
    ByteSpan,
    frames::{
        Contract,
        m68000::{MemoryError, MemoryPlacement, verify_leaf_with_memory},
    },
    memory::{Policy, StorageWindow},
};

fn window(base: u32, size: u32, space: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: ByteSpan::new(base, size).unwrap(),
        space,
        offset,
    }
}

pub(super) fn compare(rows: &mut Rows) {
    let pc = CodeLocation::new(0x1000);
    let at = AnalysisPoint::new(pc, PrivilegeMode::Supervisor);
    let contract = Contract {
        alignment: 2,
        preserves: &[Register::Data(m68000::DataRegister::D0)],
        returns: (),
        calls: &[],
    };
    let aliases = [
        0x0fff, 0x1000, 0x100b, 0x100c, 0x2fff, 0x3000, 0x3001, 0x3002, 0x3003, 0x3004, 0x7ffb,
        0x7ffc, 0x7fff, 0x8000, 0x8003, 0x8004,
    ];
    let keys = aliases.map(|offset| Some((0, offset)));
    let protected = [
        ByteSpan::new(0x3001, 3).unwrap(),
        ByteSpan::new(0x3000, 2).unwrap(),
        ByteSpan::new(0x3001, 1).unwrap(),
    ];
    for write in [false, true] {
        for (width, load, store) in [
            (1, 0x1039, 0x13c0),
            (2, 0x3039, 0x33c0),
            (4, 0x2039, 0x23c0),
        ] {
            let op = if write { store } else { load };
            let bytes: Vec<_> = [0x2f00, op, 0x5a00, 0x5000, 0x201f, 0x4e75]
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect();
            let code: Vec<_> = verify_placed_program(&bytes, pc)
                .unwrap()
                .into_iter()
                .map(|d| (d.location, d.instruction))
                .collect();
            let data = [ByteSpan::new(0x5000, width).unwrap()];
            let policy = Policy {
                readable: if write { &[] } else { &data },
                writable: if write { &data } else { &[] },
                protected: &protected,
            };
            for lane in 0..width {
                for (i, key) in keys
                    .into_iter()
                    .chain([None, Some((1, 0x8000))])
                    .enumerate()
                {
                    let mut windows = vec![window(0, 0x5000, 0, 0), window(0x7ffc, 8, 0, 0x7ffc)];
                    for j in 0..width {
                        let address = 0x5000 + j;
                        let mapped = if lane == j { key } else { Some((0, address)) };
                        if let Some((space, offset)) = mapped {
                            windows.push(window(address, 1, space, offset));
                        }
                    }
                    let placement = MemoryPlacement {
                        sp: 0x8000,
                        area: ByteSpan::new(0x7ffc, 8).unwrap(),
                        policy,
                        windows: &windows,
                    };
                    let ok = match verify_leaf_with_memory(&code, at, &contract, &placement) {
                        Ok(proof) => {
                            assert_eq!(proof.frame.peak, 4);
                            assert_eq!(proof.accesses.len(), 1);
                            assert_eq!(proof.accesses[0].1.bytes, data[0]);
                            true
                        }
                        Err(MemoryError::Alias {
                            input: 1,
                            address,
                            other,
                            ..
                        }) if address == 0x5000 + lane && key == Some((0, other)) => false,
                        Err(MemoryError::Unmapped(1, a)) if a == 0x5000 + lane && key.is_none() => {
                            false
                        }
                        r => panic!("unexpected placement result {r:?}"),
                    };
                    rows.check(
                        "leaf-access",
                        &[write.into(), width, lane, i as u32],
                        [ok.into()],
                    );
                }
            }
        }
    }
}
