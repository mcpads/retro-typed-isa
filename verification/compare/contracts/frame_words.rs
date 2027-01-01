//! Exercise the public verifiers from raw instruction words. Lean supplies
//! byte coordinates. Here the concrete prologue establishes them.
use super::Rows;
use program_analysis::{
    RegisterValue,
    calls::{Contract, Function, verify_sh2_with_literals, verify_sh4_with_literals},
};

fn check<L: Copy>(
    args: u32,
    store: bool,
    [r0, r4, r14]: [L; 3],
    verify: impl Fn(Contract<'_, L>) -> bool,
) -> [u32; 2] {
    let preserved = [r14];
    let contract = Contract {
        stack_arguments: args,
        preserves: &preserved,
        ..Default::default()
    };
    let returns = [(
        r0,
        RegisterValue::EntryOffset {
            base: if store { r4 } else { r14 },
            offset: 0,
        },
    )];
    [
        verify(contract).into(),
        verify(Contract {
            returns: &returns,
            ..contract
        })
        .into(),
    ]
}

pub(super) fn compare(rows: &mut Rows) {
    use sh2::{Location::Register as Reg, Register as R};
    use sh4::{
        FpscrState, FpuPrecision, FpuTransferSize, GeneralRegisterLocation::Primary,
        Location::General, Register as G,
    };
    let mode = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
    // Bytes allocated after saving R14, R14 adjustment, later allocation, base.
    for (layout, (local, adjust, extra, base)) in [
        (0, 0, 0, 14),
        (0, 0, 0, 15),
        (28, 0, 4, 14),
        (28, 0, 4, 15),
        (0, 1, 0, 14),
        (0, -4, 0, 14),
        (56, 0, 0, 14),
    ]
    .into_iter()
    .enumerate()
    {
        let imm = |v: i16| u16::from(v as u8);
        for args in [0, 4, 8] {
            for field in 0..16 {
                for store in [false, true] {
                    let mut words = vec![
                        0x2fe6,
                        0x7f00 | imm(-local),
                        0x6ef3,
                        0x7e00 | imm(adjust),
                        0x7f00 | imm(-extra),
                    ];
                    if store {
                        words.push(0x1040 | base << 8 | field);
                    }
                    words.extend([
                        0x5000 | base << 4 | field,
                        0x7f00 | imm(local + extra),
                        0x6ef6,
                        0x000b,
                        0x0009,
                    ]);
                    let mut code2 = vec![];
                    let mut code4 = vec![];
                    for (i, w) in words.into_iter().enumerate() {
                        let pc = 0x1000 + 2 * i as u32;
                        code2.push((pc, sh2::decode_word(w).unwrap()));
                        code4.push((pc, sh4::decode_word(w, mode).unwrap()));
                    }
                    let a = check(args, store, [R::R0, R::R4, R::R14].map(Reg), |c| {
                        verify_sh2_with_literals(
                            &[Function::new(0x1000, &code2, c)],
                            4,
                            &[],
                            |_| false,
                        )
                        .is_ok()
                    });
                    let b = check(
                        args,
                        store,
                        [G::R0, G::R4, G::R14].map(|r| General(Primary(r))),
                        |c| {
                            verify_sh4_with_literals(
                                &[Function::new(0x1000, &code4, c)],
                                mode,
                                4,
                                &[],
                                |_| false,
                            )
                            .is_ok()
                        },
                    );
                    let inputs = [layout as u32, args, field.into(), store.into()];
                    assert_eq!(a, b, "SH-2 / SH-4 disagreement {inputs:?}");
                    rows.check("frame-word", &inputs, a);
                }
            }
        }
    }
}
