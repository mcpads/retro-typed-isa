use program_analysis::{
    ByteSpan,
    calls::{Contract, Function, verify_psx},
};
use psx_r3000a::{
    Instruction as I,
    Location::{self as L, Gpr},
    Register as R,
};

const BASE: u32 = 0x4000;
const PTR: L = Gpr(R::T0);
const INDEX: L = Gpr(R::T1);
const SIZE: L = Gpr(R::A0);

fn add(rt: R, rs: R, immediate: i16) -> I {
    I::Addiu { rt, rs, immediate }
}

fn body(stride: i16) -> Vec<(u32, I)> {
    [
        add(R::T0, R::ZERO, BASE as i16),
        add(R::T1, R::ZERO, 0),
        I::Sw {
            rt: R::A1,
            base: R::T0,
            offset: 0,
        },
        add(R::T1, R::T1, 1),
        I::Sltu {
            rd: R::V0,
            rs: R::T1,
            rt: R::A0,
        },
        I::Bne {
            rs: R::V0,
            rt: R::ZERO,
            target: 8,
        },
        add(R::T0, R::T0, stride),
        I::Jr { rs: R::RA },
        I::nop(),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, op)| (i as u32 * 4, op))
    .collect()
}

fn fits(code: &[(u32, I)], count: u32, queries: &[(L, L, u32)], len: u32) -> bool {
    let buffer = ByteSpan::new(BASE, len).unwrap();
    let input = [(SIZE, count..=count)];
    let function = Function::new(
        0,
        code,
        Contract {
            requires: &input,
            ..Default::default()
        },
    )
    .with_cursors(queries);
    verify_psx(&[function], 8, |store| {
        let L::Memory(m) = store.location else {
            return false;
        };
        store
            .before
            .get(&Gpr(m.base))
            .access_span(i32::from(m.displacement), u32::from(m.byte_len))
            .is_some_and(|s| buffer.contains(s))
    })
    .is_ok()
}

#[test]
fn the_last_word_not_the_element_count_controls_the_buffer_size() {
    for stride in [4, 8, 12, 16] {
        for count in [2, 3, 4, 5, 16, 128] {
            let code = body(stride);
            let stride = stride as u32;
            let queries = [(PTR, INDEX, stride)];
            let required = (count - 1) * stride + 4;
            for len in [required - 1, required, required + 1] {
                assert_eq!(
                    fits(&code, count, &queries, len),
                    len >= required,
                    "count {count}, stride {stride}, bytes {len}"
                );
            }
        }
    }
}

#[test]
fn neither_a_proposed_stride_nor_a_comparison_alone_is_evidence() {
    let query = [(PTR, INDEX, 4)];
    for mut code in [body(4), body(8)] {
        assert!(!fits(&code, 16, &[], 64));
        if code[6].1 == add(R::T0, R::T0, 8) {
            assert!(!fits(&code, 16, &query, 64));
        }
        for (i, op) in [
            (0, add(R::T0, R::A1, 0)),
            (3, add(R::T1, R::T1, 0)),
            (
                4,
                I::Sltu {
                    rd: R::V0,
                    rs: R::T1,
                    rt: R::A1,
                },
            ),
            (
                5,
                I::Beq {
                    rs: R::V0,
                    rt: R::ZERO,
                    target: 8,
                },
            ),
            (6, add(R::T0, R::T0, 8)),
            (6, add(R::T0, R::ZERO, 0)),
        ] {
            let old = std::mem::replace(&mut code[i].1, op);
            assert!(!fits(&code, 16, &query, 64), "unexpected success at {i}");
            code[i].1 = old;
        }
    }
    let code = body(4);
    for bad in [
        &[(PTR, INDEX, 0)][..],
        &[(PTR, PTR, 1)],
        &[(Gpr(R::SP), INDEX, 4)],
        &[(PTR, INDEX, 4), (INDEX, SIZE, 4)],
        &[(PTR, INDEX, 4), (PTR, SIZE, 4)],
    ] {
        assert!(!fits(&code, 16, bad, 64));
    }
}
