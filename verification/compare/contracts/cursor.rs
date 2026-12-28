use super::Rows;
use program_analysis::{
    ByteSpan,
    calls::{Contract, Function, verify_psx},
};
use psx_r3000a::{
    Instruction::{self as I, *},
    Location::{self, Gpr},
    Register as R,
};

fn add(rt: R, rs: R, immediate: i16) -> I {
    Addiu { rt, rs, immediate }
}

fn accepts(count: u32, width: u32, stride: u32, start: u32, room: u32, variant: u32) -> bool {
    let initial = if start == 0xffff_ff00 { -256 } else { 0x4000 };
    let offset = (start as i32 - i32::from(initial)).try_into().unwrap();
    let store = match width {
        1 => Sb {
            rt: R::A1,
            base: R::T0,
            offset,
        },
        2 => Sh {
            rt: R::A1,
            base: R::T0,
            offset,
        },
        4 => Sw {
            rt: R::A1,
            base: R::T0,
            offset,
        },
        _ => unreachable!(),
    };
    let code = [
        (
            0,
            add(R::T0, if variant == 3 { R::A1 } else { R::ZERO }, initial),
        ),
        (4, add(R::T1, R::ZERO, 0)),
        (8, store),
        (12, add(R::T1, R::T1, 1)),
        (
            16,
            Sltu {
                rd: R::V0,
                rs: R::T1,
                rt: if variant == 4 { R::A1 } else { R::A0 },
            },
        ),
        (
            20,
            Bne {
                rs: R::V0,
                rt: R::ZERO,
                target: 8,
            },
        ),
        (
            24,
            add(
                R::T0,
                if variant == 5 { R::ZERO } else { R::T0 },
                stride as i16,
            ),
        ),
        (28, Jr { rs: R::RA }),
        (32, I::nop()),
    ];
    let cursor = match variant {
        1 => None,
        2 => Some((Gpr(R::T0), Gpr(R::T1), stride + 4)),
        6 => Some((Gpr(R::T0), Gpr(R::T1), 0)),
        7 => Some((Gpr(R::T0), Gpr(R::T0), stride)),
        _ => Some((Gpr(R::T0), Gpr(R::T1), stride)),
    };
    let requires = [(Gpr(R::A0), count..=count)];
    let fun = Function::new(
        0,
        &code,
        Contract {
            requires: &requires,
            ..Default::default()
        },
    )
    .with_cursors(cursor.as_slice());
    let buffer = ByteSpan::new(start, room).unwrap();
    let visited = std::cell::Cell::new(false);
    let valid = verify_psx(&[fun], 8, |store| {
        visited.set(true);
        let Location::Memory(m) = store.location else {
            return false;
        };
        store
            .before
            .get(&Gpr(m.base))
            .access_span(i32::from(m.displacement), u32::from(m.byte_len))
            .is_some_and(|span| buffer.contains(span))
    })
    .is_ok();
    valid && visited.get()
}

pub(super) fn compare(rows: &mut Rows) {
    for count in [2, 3, 16, 63, 64, 65, 255] {
        for width in [1, 2, 4] {
            for stride in [width, 4 * width, 12 * width] {
                for start in [0, 0x4000, 0xbffc, 0xffff_ff00u32] {
                    let end = (count - 1) * stride + width;
                    let mid = end.min(u32::MAX - start);
                    for room in [mid - 1, mid, mid + 1] {
                        let ok = accepts(count, width, stride, start, room, 0);
                        rows.check("cursor", &[count, width, stride, start, room], [ok as u32]);
                    }
                }
            }
        }
    }
    for variant in 0..8 {
        for stride in [4, 8, 12] {
            let ok = accepts(16, 4, stride, 0x4000, 256, variant);
            rows.check("cursor-evidence", &[variant, stride], [ok as u32]);
        }
    }
}
