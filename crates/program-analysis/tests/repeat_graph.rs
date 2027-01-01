//! Complete instructions with one intervening read/write at a time.
//! Expected addresses come from Zilog UM008011-0816 pp. 132–143 and
//! W65C816S §3.5.9 and table 5-7.
#[cfg(any(feature = "w65c816", feature = "z80-core"))]
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Policy, Reason, Violation},
};

#[cfg(any(feature = "w65c816", feature = "z80-core"))]
fn span(start: u32, len: u32) -> ByteSpan {
    ByteSpan::new(start, len).unwrap()
}

#[cfg(feature = "z80-core")]
mod zilog {
    use super::*;
    use program_analysis::memory::{Image, ImageError};
    use z80::{
        ByteOperand,
        ByteRegister::*,
        Instruction as I,
        Location::{self, ByteRegister as Reg},
        Register16::{Bc, De, Hl},
        Z80,
    };
    const TRACK: [Location; 6] = [Reg(H), Reg(L), Reg(B), Reg(C), Reg(D), Reg(E)];

    #[test]
    fn copy_reaches_the_next_instruction_and_protects_unreachable_bytes() {
        let code = [
            (0x4009, I::Ldir),
            (0x400c, I::Nop),
            (0x4000, I::LdRRImm(Hl, 0x8000)),
            (0x4003, I::LdRRImm(De, 0xc000)),
            (0x4006, I::LdRRImm(Bc, 0x100)),
            (0x400b, I::LdDEA),
        ];
        let policy = Policy {
            readable: &[span(0x8000, 256)],
            writable: &[span(0xc000, 256)],
            protected: &[],
        };
        let base = RegisterAnalysis::<Z80>::analyze(&code, 0x4000, &TRACK).unwrap();
        assert!(base.graph().successors(3).unwrap().contains(&3));
        assert!(matches!(
            base.verify_memory(&policy),
            Err(Violation::Operand {
                input: 0,
                reason: Reason::Address(Error::Unsupported),
                ..
            })
        ));
        let r = base.with_repeats().unwrap();
        assert_eq!(r.blocks(3).unwrap()[0].lengths(), 256..=256);
        assert_eq!(r.values_before(4, &Reg(D)), Some(vec![0xc1]));
        assert_eq!(r.values_after(3, &Reg(C)), Some(vec![0]));
        assert_eq!(r.values_after(3, &Reg(H)), Some(vec![0x81]));
        assert!(matches!(r.verify_memory(&policy),Err(Violation::Operand{
            input:5,reason:Reason::Outside{bytes},..
        }) if bytes==span(0xc100,1)));
        r.verify_memory(&Policy {
            writable: &[span(0xc000, 257)],
            ..policy
        })
        .unwrap();
        // Unreachable code at the last copied byte is protected by the image.
        let mut code = code;
        code[1] = (0xc0ff, I::Nop);
        let prepared = Image::<Z80>::new(&code).prepare().unwrap();
        assert!(matches!(
            prepared.verify_repeats(0x4000, &TRACK, &[], &policy),
            Err(ImageError::Write {
                input: 0,
                operand: 511,
                address: 0xc0ff,
                ..
            })
        ));
    }

    #[test]
    fn compare_exits_keep_pairs_together_and_include_the_last_failing_byte() {
        // CPIR from 12fe can leave HL=12ff,1300,1301. Combining bytes
        // independently would also require 1200,1201 or 13ff.
        let code = [
            (0, I::LdRRImm(Hl, 0x12fe)),
            (3, I::LdRRImm(Bc, 3)),
            (6, I::Cpir),
            (8, I::LdRR(ByteOperand::IndirectHl, ByteOperand::A)),
        ];
        let r = RegisterAnalysis::<Z80>::analyze(&code, 0, &TRACK)
            .unwrap()
            .with_repeats()
            .unwrap();
        assert_eq!(r.values_after(2, &Reg(C)), Some(vec![0, 1, 2]));
        assert_eq!(r.values_before(3, &Reg(L)), Some(vec![0, 1, 255]));
        let policy = Policy {
            readable: &[span(0x12fe, 3)],
            writable: &[span(0x12ff, 3)],
            protected: &[],
        };
        r.verify_memory(&policy).unwrap();
        for byte in 0x12ff..=0x1301 {
            assert!(
                matches!(r.verify_memory(&Policy{protected:&[span(byte,1)],..policy}),
                Err(Violation::Operand{input:3,reason:Reason::Protected{address,..},..}) if address==byte)
            );
        }
        assert!(matches!(
            r.verify_memory(&Policy {
                readable: &[span(0x12fe, 2)],
                ..policy
            }),
            Err(Violation::Operand {
                input: 2,
                operand: 2,
                ..
            })
        ));
    }

    #[test]
    fn missing_first_arrival_and_external_reentry_do_not_disappear() {
        let code = [(0, I::Lddr)];
        assert!(matches!(
            RegisterAnalysis::<Z80>::analyze(&code, 0, &TRACK)
                .unwrap()
                .with_repeats(),
            Err(Violation::Operand {
                input: 0,
                reason: Reason::Address(Error::Unresolved),
                ..
            })
        ));
        // Entry is the repeat itself. Outside the self-edge set DE
        // to a second destination and restart with BC=1.
        let code = [
            (0, I::Lddr),
            (2, I::LdRRImm(Hl, 0)),
            (5, I::LdRRImm(De, 0x3000)),
            (8, I::LdRRImm(Bc, 1)),
            (11, I::Jp(0)),
        ];
        let r = RegisterAnalysis::<Z80>::analyze_with_inputs(
            &code,
            0,
            &TRACK,
            &[
                (Reg(H), 0),
                (Reg(L), 0),
                (Reg(B), 0),
                (Reg(C), 1),
                (Reg(D), 0x20),
                (Reg(E), 0),
            ],
        )
        .unwrap()
        .with_repeats()
        .unwrap();
        assert_eq!(r.blocks(0).unwrap().len(), 2);
        assert_eq!(r.values_after(0, &Reg(H)), Some(vec![255]));
        assert!(
            matches!(r.verify_memory(&Policy{readable:&[span(0,1)],writable:&[span(0x2000,1)],protected:&[]}),
            Err(Violation::Operand{input:0,operand:1,reason:Reason::Outside{bytes},..}) if bytes.first()==0x3000)
        );
    }

    #[test]
    fn the_257th_arrival_widens_the_join_without_forgetting_the_last_comparison() {
        // CPIR can advance HL by 1..=256. The extra INC HL path
        // introduces one further address, 0x2101, at the common store.
        let code = [
            (0, I::LdRRImm(Hl, 0x2000)),
            (3, I::LdRRImm(Bc, 256)),
            (6, I::Cpir),
            (8, I::JpCond(z80::Condition::C, 12)),
            (11, I::IncRR(Hl)),
            (12, I::LdRR(ByteOperand::IndirectHl, ByteOperand::A)),
        ];
        let r = RegisterAnalysis::<Z80>::analyze(&code, 0, &TRACK)
            .unwrap()
            .with_repeats()
            .unwrap();
        assert_eq!(r.values_after(2, &Reg(L)), Some((0..=255).collect()));
        assert_eq!(r.values_after(2, &Reg(H)), Some(vec![0x20, 0x21]));
        assert_eq!(r.values_after(2, &Reg(C)), Some((0..=255).collect()));
        let store = (0..code.len())
            .find(|&i| r.ordinary().graph().input_index(i) == Some(5))
            .unwrap();
        assert_eq!(r.values_before(store, &Reg(B)), Some(vec![0]));
        assert_eq!(r.values_before(store, &Reg(L)), None);
        let policy = Policy {
            readable: &[span(0x2000, 256)],
            writable: &[span(0x2001, 256)],
            protected: &[],
        };
        assert!(matches!(
            r.verify_memory(&policy),
            Err(Violation::Operand {
                input: 5,
                reason: Reason::Address(Error::Unresolved),
                ..
            })
        ));
    }

    #[test]
    fn long_search_cannot_approve_a_truncated_set_of_continuations() {
        let code = [
            (0, I::LdRRImm(Hl, 0x2000)),
            (3, I::LdRRImm(Bc, 257)),
            (6, I::Cpdr),
            (8, I::LdRR(ByteOperand::A, ByteOperand::IndirectHl)),
        ];
        let r = RegisterAnalysis::<Z80>::analyze(&code, 0, &TRACK)
            .unwrap()
            .with_repeats()
            .unwrap();
        assert_eq!(r.blocks(2).unwrap()[0].lengths(), 1..=257);
        assert_eq!(r.values_after(2, &Reg(L)), None);
        let policy = Policy {
            readable: &[span(0x1f00, 257)],
            ..Default::default()
        };
        assert!(matches!(
            r.verify_memory(&policy),
            Err(Violation::Operand {
                input: 3,
                reason: Reason::Address(Error::Unresolved),
                ..
            })
        ));
        assert!(matches!(
            r.verify_memory(&Policy {
                readable: &[span(0x1f01, 256)],
                ..policy
            }),
            Err(Violation::Operand {
                input: 2,
                operand: 256,
                ..
            })
        ));
    }
}

#[cfg(feature = "w65c816")]
mod wdc {
    use super::*;
    use w65c816::{
        AccumulatorView::Full, AnalysisPoint, CodeLocation, CpuMode, Location::Register,
        RegisterLocation::*, W65C816M8X8, W65C816M16X16, Width::*, decode_bytes,
    };
    #[test]
    fn a_narrow_load_preserves_the_hidden_count_and_indexes_wrap_inside_banks() {
        // LDA #00 / MVN $12->$34 / STA $0000,Y. C starts at 01ff,
        // so after LDA the instruction moves 257 bytes.
        let mode = CpuMode::NATIVE_M8_X8;
        let pc = |offset| CodeLocation::new(0x80, offset);
        let ins = |b: &[u8]| decode_bytes(b, mode.widths()).unwrap().instruction;
        let code = [
            (pc(0), ins(&[0xa9, 0])),
            (pc(2), ins(&[0x54, 0x34, 0x12])),
            (pc(5), ins(&[0x99, 0, 0])),
        ];
        let at = AnalysisPoint::new(pc(0), mode);
        let regs = [Accumulator(Full), X(Eight), Y(Eight), DataBank].map(Register);
        let analyze = |initial: &[_]| {
            RegisterAnalysis::<W65C816M8X8>::analyze_with_inputs(&code, at, &regs, initial)
        };
        let [c, x, y, bank] = &regs;
        let [ix, iy] = [(x.clone(), 0xff), (y.clone(), 0x7f)];
        assert!(analyze(&[ix.clone(), iy.clone(), (c.clone(), 0x10000)]).is_err());
        assert!(matches!(
            analyze(&[ix.clone(), iy.clone()]).unwrap().with_repeats(),
            Err(Violation::Operand {
                input: 1,
                reason: Reason::Address(Error::Unresolved),
                ..
            })
        ));
        let r = analyze(&[ix, iy, (c.clone(), 0x1ff)])
            .unwrap()
            .with_repeats()
            .unwrap();
        assert_eq!(r.blocks(1).unwrap()[0].lengths(), 257..=257);
        for (l, expected) in [(x, 0), (y, 0x80), (c, 65535), (bank, 0x34)] {
            assert_eq!(r.values_before(2, l), Some(vec![expected]));
        }
        r.verify_memory(&Policy {
            readable: &[span(0x120000, 256)],
            writable: &[span(0x340000, 256)],
            protected: &[],
        })
        .unwrap();
    }
    #[test]
    fn move_backward_propagates_final_bank_and_full_indices() {
        // LDA #1 / LDX #0 / LDY #1 / MVP / STA $0000,Y
        let mode = CpuMode::NATIVE_M16_X16;
        let pc = |offset| CodeLocation::new(0x80, offset);
        let bytes = [
            0xa9, 1, 0, 0xa2, 0, 0, 0xa0, 1, 0, 0x44, 0x34, 0x12, 0x99, 0, 0,
        ];
        let code = [0, 3, 6, 9, 12].map(|i| {
            (
                pc(i),
                decode_bytes(&bytes[i as usize..], mode.widths())
                    .unwrap()
                    .instruction,
            )
        });
        let regs = [Accumulator(Full), X(Sixteen), Y(Sixteen), DataBank].map(Register);
        let r = RegisterAnalysis::<W65C816M16X16>::analyze(
            &code,
            AnalysisPoint::new(pc(0), mode),
            &regs,
        )
        .unwrap()
        .with_repeats()
        .unwrap();
        assert_eq!(r.values_before(4, &regs[1]), Some(vec![0xfffe]));
        assert_eq!(r.values_before(4, &regs[2]), Some(vec![0xffff]));
        let policy = Policy {
            readable: &[span(0x120000, 1), span(0x12ffff, 1)],
            writable: &[span(0x340000, 2)],
            protected: &[],
        };
        assert!(
            matches!(r.verify_memory(&policy),Err(Violation::Operand{input:4,reason:Reason::Outside{bytes},..})
            if bytes.first()==0x34ffff)
        );
    }
}
