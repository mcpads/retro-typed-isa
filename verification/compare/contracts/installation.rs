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

    // The output is supplied separately from both typed instructions
    // and the aligned pool. Compare both public entry points with Lean.
    use program_analysis::memory::Image;
    for start in [0x1000_u32, 0xffff_fff4] {
        let code = [(start + 4, Nop), (start, Rts)];
        let words = [(start + 8, [0, 0x55, 0xaa, 0xff])];
        let prepared = Image::<sh2::Sh2>::new(&code)
            .with_literals(&words)
            .prepare()
            .unwrap();
        for skip in [0, 1, 2, 3, 7] {
            for count in [0, 4, 10, 11, 12, 13, 14] {
                for change in 0..=14 {
                    let mut file: [u8; 14] = [9, 7, 0, 11, 1, 2, 0, 9, 3, 4, 0, 0x55, 0xaa, 0xff];
                    if let Some(x) = file.get_mut(change) {
                        *x = x.wrapping_add(1);
                    }
                    let slice = &file[skip..file.len().min(skip + count)];
                    let base = start - 2 + skip as u32;
                    let installed = prepared.check_linear_output(slice, base);
                    let mapped = prepared.check_output(slice, |a| {
                        usize::try_from(i64::from(a) - i64::from(base)).ok()
                    });
                    assert_eq!(installed, mapped);
                    rows.check(
                        "linear-output",
                        &[start, skip as u32, count as u32, change as u32],
                        [installed.is_ok().into()],
                    );
                }
            }
        }
    }
}
