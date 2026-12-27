//! Expected inputs only. Check every position, including equal windows
//! reached by different layouts or permission templates.
use std::fmt::Write;

type Layout = [u32; 5]; // base, first, last, stride, width
type Span = (u32, u32);
const TOP: u32 = u32::MAX;

fn layouts() -> Vec<Layout> {
    let mut all = vec![
        [0, 0, TOP, 1, 1],
        [0, TOP, TOP, 1, 1],
        [0, 0, 1, TOP, 1],
        [0, 0, TOP / 2, 2, 1],
        [1, 0, TOP / 2, 2, 1],
        [0, 0, 65535, 65537, 1],
        [65535, 0, 65535, 65536, 1],
        [7, 2, 253, 123457, 859],
        [11, 3, 341, 93457, 63],
    ];
    // Five transfers anchored at either end of the address space.
    for stride in [7, 4, 2, 1] {
        for width in [8, 4, 2, 1] {
            for first in [2, 0] {
                let last = first + 4;
                for base in [TOP - last * stride - (width - 1), 0] {
                    all.push([base, first, last, stride, width]);
                }
            }
        }
    }
    all
}

fn fields([base, first, last, stride, width]: Layout) -> String {
    format!("{base} {first} {last} {stride} {width}")
}

fn spans(items: &[Span]) -> String {
    let mut s = items.len().to_string();
    for (lo, hi) in items {
        write!(&mut s, " {lo} {hi}").unwrap();
    }
    s
}

fn windows(layout: Layout, visit: &mut impl FnMut(&'static str, String)) {
    let [base, first, last, stride, width] = layout;
    let header = fields(layout);
    let lo = base + stride * first;
    let end = base + stride * last;
    let hi = end + (width - 1);
    let middle = lo + stride * ((last - first) / 2);
    let left = (lo, lo + (width - 1));
    let right = (end, hi);
    let point = (middle, middle);
    let front = (lo, middle);
    let back = (middle.saturating_add(1).min(hi), hi);
    for (a, b) in [
        left,
        right,
        point,
        front,
        back,
        (0, lo.saturating_sub(1)),
        (hi.saturating_sub(1), hi),
    ] {
        visit("overlap", format!("{header} {a} {b}"));
    }
    let grants: &[&[Span]] = &[
        &[],
        &[(lo, hi)],
        &[left],
        &[right, left],
        &[back, front],
        &[back, front, back, point],
        &[(middle, hi), front],
        &[right, left, point],
    ];
    let blocks: &[&[Span]] = &[
        &[],
        &[point],
        &[right, left],
        &[back, front, point],
        &[point, front],
    ];
    for grant in grants {
        let g = spans(grant);
        visit("policy", format!("{header} r {g} 0"));
        for block in blocks {
            visit("policy", format!("{header} w {g} {}", spans(block)));
        }
    }
}

pub fn each(mut visit: impl FnMut(&'static str, String)) {
    for field in 0..4096 {
        visit("arm", field.to_string());
    }
    for words in [2, 4, 8] {
        for save in 0..words {
            for write in 0..words {
                for src in [0, 14] {
                    for load in 0..words {
                        visit("frame", format!("{words} {save} {write} {src} {load}"));
                    }
                }
            }
        }
    }
    let valid = layouts();
    let overflow = [[0, 0, TOP, 2, 1], [1, 0, TOP, 1, 1], [TOP, 0, 0, 1, 2]];
    for layout in valid.iter().chain(&overflow) {
        for align in [0, 1, 2, 3, 4, 8, 1u32 << 31] {
            visit("layout", format!("{} {align}", fields(*layout)));
        }
    }
    for &a in &valid {
        windows(a, &mut visit);
        for &b in &valid {
            visit("shared", format!("{} {}", fields(a), fields(b)));
        }
    }
    for imm in 0..=u16::MAX {
        visit("andi", imm.to_string());
    }
    for imm in 0..=u8::MAX {
        visit("sh", imm.to_string());
    }
    let masks = [
        0, 1, 2, 0x18, 0x7f, 0x80, 0xfe, 0xff, 0x101, 0x1fe, 0x1ff, 0x5555, 0xaaaa, 0x8001, 0xff00,
        0xffff,
    ];
    for a in masks {
        for b in masks {
            let word = |imm| 0x3088_0000u32 | imm;
            visit("join", format!("{} {}", word(a), word(b)));
        }
    }
}
