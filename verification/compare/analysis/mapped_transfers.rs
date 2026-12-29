//! Decode the Hudson bus operations at SP=2 and place five logical
//! windows. Compare the actual event identities, including their order.
use super::Rows;
use program_analysis::{
    ByteSpan,
    memory::{StorageWindow, block::Block},
};

fn window(first: u32, n: u32, space: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: ByteSpan::new(first, n).unwrap(),
        space,
        offset,
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for op in [0x73, 0xc3, 0xd3, 0xe3, 0xf3] {
        let ins = huc6280::decode_bytes(&[op, 2, 0x10, 2, 0x30, 3, 0]).unwrap();
        let block = Block::huc6280(&ins, 2).unwrap();
        assert_eq!(block.events().count(), 12);
        for space in [1, 2] {
            for offset in 1..=3 {
                for stack in 0..5 {
                    let mut map = [
                        window(0x1000, 5, 1, 2),
                        window(0x3000, 5, space, offset),
                        window(0x2100, 1, 3, 0),
                        window(0x2101, 1, 3, 1),
                        window(0x2102, 1, 3, 2),
                    ];
                    match stack {
                        0 => (),
                        1 => {
                            map[3].offset = 0;
                            map[4].offset = 0;
                        }
                        2 => map[4] = window(0x2102, 1, 1, 4),
                        3 => map[2] = window(0x2100, 1, 2, 4),
                        _ => map[2] = window(0x2100, 1, 2, 6),
                    }
                    let index = |event| block.events().position(|e| e == event).unwrap() as u32;
                    let result = match block.first_mapped_dependency(&map).unwrap() {
                        Some(dep) => vec![
                            1,
                            index(dep.reader),
                            index(dep.writer),
                            dep.space,
                            dep.offset,
                        ],
                        None => vec![0],
                    };
                    rows.check(
                        "mappedTransfers",
                        &[op.into(), space, offset, stack],
                        result,
                    );
                }
            }
        }
    }
}
