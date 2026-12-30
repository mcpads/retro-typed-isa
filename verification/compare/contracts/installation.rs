//! File positions are intentionally unrelated to addresses or byte order.
use super::Rows;
use program_analysis::calls::{Function, verify_sh2_with_literals};
use sh2::Instruction::{Nop, Rts};

pub(super) fn compare(rows: &mut Rows) {
    let first = [(0x1000, Rts), (0x1002, Nop)];
    let second = [(0x2000, Rts), (0x2002, Nop)];
    let proof = verify_sh2_with_literals(
        &[
            Function::new(0x1000, &first, Default::default()),
            Function::new(0x2000, &second, Default::default()),
        ],
        4,
        &[(0x3000, [0, 0x55, 0xaa, 0xff])],
        |_| false,
    )
    .unwrap();

    // Each row changes the mapping of one logical byte to any offset,
    // past the end or absent, and optionally changes its original value.
    const POS: [usize; 12] = [3, 8, 1, 6, 11, 4, 9, 2, 7, 0, 5, 10];
    const IMAGE: [u8; 12] = [0x55, 0, 9, 0, 11, 0xaa, 9, 0, 11, 0, 0xff, 0];
    for (i, &original) in POS.iter().enumerate() {
        for j in 0..=13 {
            let map = |address| {
                let k = match address {
                    0x1000..=0x1003 => address - 0x1000,
                    0x2000..=0x2003 => address - 0x2000 + 4,
                    0x3000..=0x3003 => address - 0x3000 + 8,
                    _ => return None,
                } as usize;
                if k == i {
                    (j != 13).then_some(j)
                } else {
                    Some(POS[k])
                }
            };
            for change in [0, 1] {
                let mut output = IMAGE;
                output[original] = output[original].wrapping_add(change);
                let ok = proof.check_output(&output, map).is_ok();
                rows.check(
                    "installed-calls",
                    &[i as u32, j as u32, change.into()],
                    [ok.into()],
                );
            }
        }
    }
}
