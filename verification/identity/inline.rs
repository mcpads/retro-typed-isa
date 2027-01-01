//! Caller storage for each explicit profile. The source tables in identity.md
//! supply both the wire bytes and the separate typed instruction. Keep setup
//! and owned encoding outside the observed region of an allocation check.
use std::fmt::Debug;
use std::num::NonZeroUsize;
use typed_isa_core::{EncodeIntoError, InlineEncode, UnplacedEncode};

fn storage<E: Debug>(
    expected: &[u8],
    lend: impl FnOnce(&mut dyn FnMut(&[u8]) -> u8) -> Result<u8, E>,
    write: impl Fn(&mut [u8]) -> Result<NonZeroUsize, EncodeIntoError<E>>,
) {
    let mut calls = 0;
    let value = lend(&mut |bytes| {
        assert_eq!(bytes, expected);
        calls += 1;
        0xd3
    });
    assert_eq!((calls, value.unwrap()), (1, 0xd3));

    // A roomier slice must not change the length or its trailing byte.
    // Check every shorter slice, including zero and a partial Thumb BL.
    let n = expected.len();
    for capacity in 0..=n + 1 {
        let mut actual = [0x5a; 18];
        let mut wanted = actual;
        let result = write(&mut actual[1..1 + capacity]);
        if capacity < n {
            assert!(matches!(result,
                Err(EncodeIntoError::BufferTooSmall { needed, available })
                    if (needed, available) == (n, capacity)
            ));
        } else {
            assert_eq!(result.unwrap().get(), n);
            wanted[1..1 + n].copy_from_slice(expected);
        }
        assert_eq!(actual, wanted);
    }
}

// Both the instruction and the required byte prefix are supplied by
// the manual fixtures, independently of either codec.
fn source<P: typed_isa_core::TypedIsa>(
    pc: &P::CodeLocation,
    expected: &[u8],
    instruction: &P::Instruction,
) {
    let mut wire = expected.to_vec();
    wire.extend([0x7e, 0x39, 0xd5, 0x88]);
    let decoded = P::decode_one(&wire, pc).unwrap();
    assert_eq!(decoded.instruction(), instruction, "{}", P::PROFILE_ID);
    assert_eq!(decoded.source().as_slice(), expected, "{}", P::PROFILE_ID);
    let mut calls = 0;
    let result = P::with_decoded(&wire, pc, |op, bytes| {
        calls += 1;
        assert_eq!(&op, instruction, "{}", P::PROFILE_ID);
        assert_eq!(bytes, expected, "{}", P::PROFILE_ID);
        assert!(
            std::ptr::eq(bytes.as_ptr(), wire.as_ptr()),
            "{}",
            P::PROFILE_ID
        );
        0x71
    });
    assert_eq!((calls, result.unwrap()), (1, 0x71), "{}", P::PROFILE_ID);
    for end in 0..expected.len() {
        let short = &wire[..end];
        assert!(
            P::with_decoded(short, pc, |_, _| panic!("accepted a truncated source")).is_err(),
            "{} prefix {end}",
            P::PROFILE_ID
        );
        assert!(
            P::decode_one(&wire[..end], pc).is_err(),
            "{} prefix {end}",
            P::PROFILE_ID
        );
    }
}

struct Samples<F>(F);

impl<F: FnMut(&'static str, &mut dyn FnMut())> Samples<F> {
    fn placed<P: InlineEncode>(
        &mut self,
        pc: P::CodeLocation,
        bytes: &[u8],
        instruction: P::Instruction,
        extra: impl Fn(&P::Instruction),
    ) {
        source::<P>(&pc, bytes, &instruction);
        let owned = P::encode_one(&instruction, &pc).unwrap();
        assert_eq!(owned.as_slice(), bytes, "{}", P::PROFILE_ID);
        (self.0)(P::PROFILE_ID, &mut || {
            storage(
                bytes,
                |consume| P::with_encoded(&instruction, &pc, consume),
                |out| P::encode_into(&instruction, &pc, out),
            );
            extra(&instruction);
        });
    }

    fn both<P: UnplacedEncode>(
        &mut self,
        pc: P::CodeLocation,
        bytes: &[u8],
        instruction: P::Instruction,
    ) {
        self.placed::<P>(pc, bytes, instruction, |i| {
            storage(
                bytes,
                |consume| P::with_unplaced(i, consume),
                |out| P::encode_unplaced_into(i, out),
            );
        });
    }

    fn arm_and_superh(&mut self) {
        use arm7tdmi as a;
        use arm946e_s as v5;
        // ARM DDI 0100I A4 and A7. Thumb BL(-6) = -4096 + 2 * 2045.
        let bx = a::ArmInstruction::BranchExchange {
            condition: a::Condition::Always,
            target: a::Register::LINK,
        };
        let word = [0x1e, 0xff, 0x2f, 0xe1];
        self.both::<a::Arm7TdmiArm>(0x1000, &word, bx);
        self.both::<v5::Arm946EsArm>(0x1000, &word, v5::ArmInstruction::Armv4T(bx));
        self.both::<a::Arm7TdmiThumb>(
            0x1002,
            &[0xff, 0xf7, 0xfd, 0xff],
            a::ThumbInstruction::BranchLink { displacement: -6 },
        );
        self.both::<v5::Arm946EsThumb>(
            0x1002,
            &[0x56, 0xbe],
            v5::ThumbInstruction::Breakpoint { comment: 0x56 },
        );
        // SH-2 Appendix A and SH-4 §§7.3, 9.28–9.29. Same RTS, opposite byte order.
        self.both::<sh2::Sh2>(0x1000, &[0, 0x0b], sh2::Instruction::Rts);
        self.both::<sh4::Sh4Pr0Sz0>(0x1000, &[0x0b, 0], sh4::Instruction::Rts);
        self.both::<sh4::Sh4Pr0Sz1>(0x1000, &[8, 0], sh4::Instruction::ClrT);
        self.both::<sh4::Sh4Pr1Sz0>(
            0x1000,
            &[0xad, 0xf2],
            sh4::Instruction::Fcnvsd {
                drn: sh4::DoubleRegister::new(2).unwrap(),
            },
        );
        self.both::<sh4::Sh4Pr1Sz1>(0x1000, &[9, 0], sh4::Instruction::Nop);
    }

    fn byte_operands(&mut self) {
        // MOS Appendix D, Hudson S8-88..100, Game Boy CPU table, Zilog UM0080.
        let lda = rp2a03::Instruction::new(
            rp2a03::Mnemonic::Lda,
            rp2a03::AddressingMode::Absolute,
            rp2a03::Operand::Word(0x8235),
        )
        .unwrap();
        self.both::<rp2a03::Rp2A03>(0x8000, &[0xad, 0x35, 0x82], lda);
        let tii = huc6280::Instruction::new(
            huc6280::Mnemonic::Tii,
            huc6280::AddressingMode::BlockTransfer,
            huc6280::Operand::BlockTransfer {
                source: 0x2391,
                destination: 0xa758,
                length: 0xc561,
            },
        )
        .unwrap();
        self.both::<huc6280::HuC6280>(0x8000, &[0x73, 0x91, 0x23, 0x58, 0xa7, 0x61, 0xc5], tii);
        self.both::<sm83::Sm83>(0x4000, &[0x76], sm83::Instruction::Halt);
        let bit = z80::Instruction::BitIxDisp(5, z80::IndexRegister::Iy, -3);
        self.both::<z80::Z80>(0x4000, &[0xfd, 0xcb, 0xfd, 0x6e], bit);

        // WDC Table 5-4. M controls A9 and X controls A2.
        use w65c816::{
            AddressingMode::Immediate,
            Instruction,
            Mnemonic::{Lda, Ldx},
            Operand::{Byte, Word},
        };
        let pc = w65c816::CodeLocation::new(3, 0x8000);
        let load = |op, value| Instruction::new(op, Immediate, value);
        self.both::<w65c816::W65C816M8X8>(pc, &[0xa9, 0x35], load(Lda, Byte(0x35)));
        self.both::<w65c816::W65C816M8X16>(pc, &[0xa2, 0x35, 0x82], load(Ldx, Word(0x8235)));
        self.both::<w65c816::W65C816M16X8>(pc, &[0xa2, 0x35], load(Ldx, Byte(0x35)));
        self.both::<w65c816::W65C816M16X16>(pc, &[0xa9, 0x35, 0x82], load(Lda, Word(0x8235)));
    }

    fn extensions(&mut self) {
        // MC68000 PRM §4 MOVE.L immediate to absolute long. Both operands
        // need two extension words, source first.
        use m68000::{EffectiveAddress as Ea, Immediate, OperandSize};
        let mov = m68000::Instruction::Move {
            size: OperandSize::Long,
            source: Ea::Immediate(Immediate::Long(0x1234_5678)),
            destination: Ea::AbsoluteLong(0x00ab_cdef),
        };
        self.both::<m68000::Mc68000>(
            m68000::CodeLocation::new(0x1000),
            &[0x23, 0xfc, 0x12, 0x34, 0x56, 0x78, 0, 0xab, 0xcd, 0xef],
            mov,
        );
        // Toshiba CPU900H Appendix C and NEC U10082 §5.1, format IV.
        let call = tlcs900h::Instruction::Main(tlcs900h::MainInstruction::CallDirect24(0x8f4596));
        self.both::<tlcs900h::Tlcs900H>(0, &[0x1d, 0x96, 0x45, 0x8f], call);
        let jal = v810::Instruction::JumpAndLink(0x12_3456);
        self.both::<v810::V810>(0x1000, &[0x12, 0xac, 0x56, 0x34], jal);

        // V Series ch. 2 and V30MZ Appendix A. REP MOVSW.
        let pc = v30::CodeLocation {
            seg: 0x1234,
            off: 0x1000,
        };
        let rep = v30::Instruction::Rep(Box::new(v30::Instruction::Movsw));
        let mz = v30mz::Instruction::new(rep.clone()).unwrap();
        self.both::<v30::V30>(pc, &[0xf3, 0xa5], rep);
        self.both::<v30mz::V30Mz>(pc, &[0xf3, 0xa5], mz);

        // Intel 80386 PRM ch. 17 JNE rel16/32 without an override.
        use i386::{
            CodeMode::*, Condition::NotEqual, Operation::ConditionalJump, RelativeDisplacement::*,
        };
        let pc = i386::CodeLocation::new(0, 0x1000);
        let jne = |mode, displacement| {
            i386::Instruction::new(
                mode,
                i386::PrefixSequence::new(vec![]).unwrap(),
                ConditionalJump(NotEqual),
                vec![i386::Operand::Relative(displacement)],
            )
            .unwrap()
        };
        self.both::<i386::I386Code16>(pc, &[0x0f, 0x85, 0x45, 0x23], jne(Code16, Word(0x2345)));
        self.both::<i386::I386Code32>(
            pc,
            &[0x0f, 0x85, 0x78, 0x56, 0x34, 0x12],
            jne(Code32, Doubleword(0x1234_5678)),
        );
    }

    fn jumps(&mut self) {
        // J-format in the MIPS diagrams in identity.md. PC+4 supplies the
        // region and 0x1014 / 4 gives the encoded target field.
        let le = &[0x05, 0x04, 0, 0x08];
        let be = &[0x08, 0, 0x04, 0x05];
        let target = 0x1014;
        let psx = psx_r3000a::Instruction::J { target };
        let psp = allegrex::Instruction::Jump {
            link: false,
            target,
        };
        let ee =
            r5900::Instruction::new(r5900::InstructionForm::J, r5900::Operands::Jump { target })
                .unwrap();
        let vr = vr4300::Instruction::Jump {
            link: false,
            target: u64::from(target),
        };
        self.placed::<psx_r3000a::PsxR3000A>(0x1000, le, psx, |_| {});
        self.placed::<allegrex::Allegrex>(0x1000, le, psp, |_| {});
        self.placed::<r5900::R5900>(0x1000, le, ee, |_| {});
        self.placed::<vr4300::Vr4300Fr0>(0x1000, be, vr, |_| {});
        self.placed::<vr4300::Vr4300Fr1>(0x1000, be, vr, |_| {});

        // IBM Gekko and 750CL Appendix A, B relative to the current PC.
        use powerpc_gekko_750cl as p;
        let b =
            p::Instruction::new(p::InstructionForm::B, [p::Operand::BranchTarget(target)]).unwrap();
        let bytes = &[0x48, 0, 0, 0x14];
        self.placed::<p::PowerPcGekko>(0x1000, bytes, b.clone(), |_| {});
        self.placed::<p::PowerPc750Cl>(0x1000, bytes, b, |_| {});
    }
}

pub(crate) fn samples(observe: &mut impl FnMut(&'static str, &mut dyn FnMut())) {
    let mut s = Samples(observe);
    s.arm_and_superh();
    s.byte_operands();
    s.extensions();
    s.jumps();
}

#[test]
fn borrowed_and_buffered_bytes_for_every_profile() {
    let mut profiles = std::collections::BTreeSet::new();
    samples(&mut |profile, check| {
        assert!(profiles.insert(profile), "{profile}");
        check();
    });
    assert_eq!(profiles.len(), 31);
}

#[test]
fn repeated_prefixes_belong_to_the_source_even_when_lowering_shortens_it() {
    // NEC V Series ch. 2 and V30MZ A13761, repeated REP MOVSW.
    let pc = v30::CodeLocation {
        seg: 0x1200,
        off: 0x300,
    };
    let rep = v30::Instruction::Rep(Box::new(v30::Instruction::Movsw));
    let wire = [0xf3, 0xf3, 0xa5];
    source::<v30::V30>(&pc, &wire, &rep);
    source::<v30mz::V30Mz>(&pc, &wire, &v30mz::Instruction::new(rep).unwrap());
}
