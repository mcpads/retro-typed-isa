//! SH-1/SH-2/SH-DSP Software Manual §§5–6 and SH-4 Software Manual §9.
//! Derive the updating integer moves and MAC forms from the word fields.
//! In particular, don't use the profile's operand table as our oracle.
use program_analysis::{ByteSpan, RegisterAnalysis};
use sh4::{AnalysisPoint, FloatBank, GeneralRegisterBank, Sh4Pr0Sz0};
use typed_isa_core::AccessKind::{Read, Write};

#[test]
fn updating_moves_and_mac_select_the_right_registers_and_count_each_increment() {
    let at = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(
        0x8000,
        GeneralRegisterBank::Primary,
        FloatBank::Primary,
    );
    for n in 0u16..16 {
        for m in 0u16..16 {
            let base = |r: u16| 0x4000 + 0x100 * u32::from(r);
            for form in [
                0x2004, 0x2005, 0x2006, 0x6004, 0x6005, 0x6006, 0x000f, 0x400f,
            ] {
                let bits = form | n << 8 | m << 4;
                let mac = form & 15 == 15;
                let store = form >> 12 == 2;
                let size = match form {
                    0x000f => 4,
                    0x400f => 2,
                    _ => 1u32 << (form & 3),
                };
                let pointer = if store { n } else { m };
                let first = base(pointer) - if store { size } else { 0 };
                let after = if store {
                    Some(first)
                } else if n == m && !mac {
                    None
                } else {
                    Some(first + if n == m { size * 2 } else { size })
                };
                let other = if mac {
                    Some(base(n) + size)
                } else if store {
                    Some(base(m))
                } else {
                    None
                };
                let bytes = |addr| Ok(ByteSpan::new(addr, size).unwrap());
                macro_rules! exercise {
                    ($cpu:ty,$op:expr,$entry:expr,$reg:expr) => {{
                        let r = $reg;
                        let mut inputs = vec![(r(pointer), base(pointer))];
                        if m != n {
                            inputs.push((
                                r(if store { m } else { n }),
                                base(if store { m } else { n }),
                            ));
                        }
                        let regs = inputs.iter().map(|&(l, _)| l).collect::<Vec<_>>();
                        let a = RegisterAnalysis::<$cpu>::analyze_with_inputs(
                            &[(0x8000, $op)],
                            $entry,
                            &regs,
                            &inputs,
                        )
                        .unwrap();
                        let ops = a.memory_operands(0).unwrap();
                        assert_eq!(ops.len(), if mac { 2 } else { 1 }, "{bits:04x}");
                        assert!(
                            ops.iter()
                                .all(|o| o.source.kind == if store { Write } else { Read })
                        );
                        assert!(ops.iter().any(|o| o.bytes == bytes(first)), "{bits:04x}");
                        if mac {
                            // Rn advances before the Rm read. Even for m==n each
                            // resolved operand must point back to its own symbolic address.
                            assert_ne!(
                                ops[0].source.location, ops[1].source.location,
                                "{bits:04x}"
                            );
                            assert_eq!(ops[0].bytes, bytes(base(n)), "{bits:04x}");
                            assert_eq!(
                                ops[1].bytes,
                                bytes(base(m) + if m == n { size } else { 0 }),
                                "{bits:04x}"
                            );
                        }
                        assert_eq!(
                            a.after(0, &r(pointer)).unwrap().constant,
                            after,
                            "{bits:04x}"
                        );
                        if m != n {
                            assert_eq!(
                                a.after(0, &r(if store { m } else { n })).unwrap().constant,
                                other,
                                "{bits:04x}"
                            );
                        }
                    }};
                }
                exercise!(sh2::Sh2, sh2::decode_word(bits).unwrap(), 0x8000, |r| {
                    sh2::Location::Register(sh2::Register::new(r as u8).unwrap())
                });
                exercise!(
                    Sh4Pr0Sz0,
                    sh4::decode_word(bits, at.fpscr.unwrap()).unwrap(),
                    at,
                    |r| sh4::Location::General(
                        at.general_register(sh4::Register::new(r as u8).unwrap())
                    )
                );
            }
        }
    }
}
