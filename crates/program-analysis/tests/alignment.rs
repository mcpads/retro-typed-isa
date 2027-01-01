//! Renesas SH-4 Software Manual §2.5, §5 Data Address Error and §9
//! (MOV, FMOV, MAC, TAS). SH-2 SH7047 hardware manual, Address Error
//! Sources. The constants below come from the instruction formats.
use program_analysis::{
    ByteSpan,
    alignment::{Access, Error, check, check_indexed, verify_sh2, verify_sh4},
};
use sh4::{
    AnalysisPoint, BankedRegister, FloatBank, GeneralRegisterBank as Bank,
    GeneralRegisterLocation as G, Instruction as I, Location as L, Register as R, Sh4Pr0Sz0,
    Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    TypedIsa,
};

fn point() -> AnalysisPoint {
    AnalysisPoint::for_profile::<Sh4Pr0Sz0>(0x1002, Bank::Primary, FloatBank::Primary)
}
fn access(kind: typed_isa_core::AccessKind, addr: u32, width: u32) -> Access {
    Access {
        kind,
        bytes: ByteSpan::new(addr, width).unwrap(),
    }
}

#[test]
fn validates_the_whole_progression_including_nonzero_first_indices() {
    assert_eq!(
        check_indexed(2, 1..=1, 2, 4, 4).unwrap(),
        ByteSpan::new(4, 4).unwrap()
    );
    assert_eq!(
        check_indexed(2, 1..=3, 2, 4, 4),
        Err(Error::Misaligned {
            address: 6,
            alignment: 4
        })
    );
    assert_eq!(
        check_indexed(4, 1..=3, 8, 4, 4).unwrap(),
        ByteSpan::new(12, 20).unwrap()
    );
    assert_eq!(check(2, 4, 2).unwrap(), ByteSpan::new(2, 4).unwrap());
    assert_eq!(check(u32::MAX, 1, 1).unwrap().last(), u32::MAX);
    assert_eq!(
        check_indexed(0, 0..=u32::MAX, 1, 1, 1).unwrap().last(),
        u32::MAX
    );
    assert_eq!(check(0xffff_fffc, 8, 4), Err(Error::Overflow));
    assert_eq!(
        check_indexed(0, 0..=0x8000_0000, 2, 2, 2),
        Err(Error::Overflow)
    );
    assert_eq!(
        check_indexed(u32::MAX, 0..=1, 1, 1, 1),
        Err(Error::Overflow)
    );
    for (i, s, w, a) in [
        (1, 1, 0, 1),
        (1, 1, 1, 0),
        (1, 1, 1, 3),
        (1, 0, 1, 1),
        (2, 1, 1, 1),
    ] {
        assert_eq!(check_indexed(0, i..=1, s, w, a), Err(Error::InvalidLayout));
    }
}

#[test]
fn the_same_base_is_legal_for_a_halfword_but_not_a_longword() {
    let val = |l: L| (l == L::General(G::Primary(R::R5))).then_some(0x2002);
    // MOV.L @(8,R5),R2 and MOV.W @(2,R5),R0.
    let load = |word: u16| {
        *Sh4Pr0Sz0::decode_one(&word.to_le_bytes(), &0x1002)
            .unwrap()
            .instruction()
    };
    assert_eq!(
        verify_sh4::<Sh4Pr0Sz0>(&load(0x5252), point(), val),
        Err(Error::Misaligned {
            address: 0x200a,
            alignment: 4
        })
    );
    assert_eq!(
        verify_sh4::<Sh4Pr0Sz0>(&load(0x8551), point(), val).unwrap(),
        [access(Read, 0x2004, 2)]
    );
    // OR.B #1,@(R0,GBR) is a pure byte read-modify-write.
    let byte = load(0xcf01);
    let addr = |l| match l {
        L::Gbr => Some(5),
        L::General(G::Primary(R::R0)) => Some(2),
        _ => None,
    };
    assert_eq!(
        verify_sh4::<Sh4Pr0Sz0>(&byte, point(), addr).unwrap(),
        [access(Read, 7, 1), access(Write, 7, 1)]
    );
}

#[test]
fn uses_pre_instruction_inputs_with_checked_address_arithmetic() {
    let push = I::MovLStorePreDec {
        rm: R::R3,
        rn: R::R15,
    };
    let pop = I::MovLLoadPostInc {
        rm: R::R15,
        rn: R::R3,
    };
    let verify = |op: &I, value| verify_sh4::<Sh4Pr0Sz0>(op, point(), |_| Some(value));
    assert_eq!(verify(&push, 4).unwrap(), [access(Write, 0, 4)]);
    assert_eq!(verify(&push, 0), Err(Error::Overflow));
    assert_eq!(
        verify(&pop, 0xffff_fffc).unwrap(),
        [access(Read, 0xffff_fffc, 4)]
    );
    assert_eq!(
        verify(&I::MovLGbrLoad { disp: 2 }, 0xffff_fff8),
        Err(Error::Overflow)
    );
    let load = I::MovLPcRel { disp: 2, rn: R::R4 };
    assert_eq!(
        verify_sh4::<Sh4Pr0Sz0>(&load, point(), |_| None).unwrap(),
        [access(Read, 0x100c, 4)]
    );
    let end = AnalysisPoint {
        location: 0xffff_fffc,
        ..point()
    };
    assert_eq!(
        verify_sh4::<Sh4Pr0Sz0>(&load, end, |_| None),
        Err(Error::Overflow)
    );
}

#[test]
fn indices_use_the_selected_r0_and_missing_inputs_never_count_as_zero() {
    let op = I::MovLR0LoadIndexed {
        rm: R::R9,
        rn: R::R1,
    };
    let pt = AnalysisPoint {
        general_bank: Bank::Banked,
        ..point()
    };
    let verify = |base: u32, index: Option<u32>| {
        verify_sh4::<Sh4Pr0Sz0>(&op, pt, |l| match l {
            L::General(G::Banked(BankedRegister::R0)) => index,
            L::General(G::Primary(R::R9)) => Some(base),
            _ => None,
        })
    };
    assert_eq!(verify(3, Some(5)).unwrap(), [access(Read, 8, 4)]);
    assert_eq!(verify(3, None), Err(Error::Unresolved));
    assert_eq!(verify(u32::MAX, Some(1)), Err(Error::Overflow));
    let unknown = AnalysisPoint {
        general_bank: Bank::Unknown,
        ..point()
    };
    assert_eq!(
        verify_sh4::<Sh4Pr0Sz0>(&op, unknown, |_| Some(0)),
        Err(Error::Unresolved)
    );
    let gbr = I::AndB { imm: 1 };
    let result = verify_sh4::<Sh4Pr0Sz0>(&gbr, pt, |l| match l {
        L::Gbr => Some(19),
        L::General(G::Banked(BankedRegister::R0)) => Some(2),
        _ => None,
    })
    .unwrap();
    assert_eq!(result, [access(Read, 21, 1), access(Write, 21, 1)]);
}

#[test]
fn fpscr_selects_the_transfer_width_in_both_precision_modes() {
    // Fn m8 is FMOV.S @Rm,FRn or FMOV @Rm,DRn.
    macro_rules! load {
        ($p:ty,$base:expr) => {{
            let pt = AnalysisPoint::for_profile::<$p>(0x1002, Bank::Primary, FloatBank::Primary);
            let op = *<$p>::decode_one(&0xf218_u16.to_le_bytes(), &pt.location)
                .unwrap()
                .instruction();
            verify_sh4::<$p>(&op, pt, |_| Some($base))
        }};
    }
    assert_eq!(load!(Sh4Pr0Sz0, 4).unwrap(), [access(Read, 4, 4)]);
    assert_eq!(load!(Sh4Pr1Sz0, 4).unwrap(), [access(Read, 4, 4)]);
    assert_eq!(
        load!(Sh4Pr0Sz1, 4),
        Err(Error::Misaligned {
            address: 4,
            alignment: 8
        })
    );
    assert_eq!(load!(Sh4Pr0Sz1, 8).unwrap(), [access(Read, 8, 8)]);
    let pair = *Sh4Pr0Sz1::decode_one(&0xf218_u16.to_le_bytes(), &0x1002)
        .unwrap()
        .instruction();
    let reserved =
        AnalysisPoint::for_profile::<Sh4Pr1Sz1>(0x1002, Bank::Primary, FloatBank::Primary);
    assert_eq!(
        verify_sh4::<Sh4Pr1Sz1>(&pair, reserved, |_| Some(8)),
        Err(Error::Instruction)
    );
    assert_eq!(
        verify_sh4::<Sh4Pr0Sz0>(&pair, point(), |_| Some(8)),
        Err(Error::Instruction)
    );
    assert_eq!(
        verify_sh4::<Sh4Pr0Sz1>(&pair, point(), |_| Some(8)),
        Err(Error::Instruction)
    );
}

#[test]
fn mac_checks_both_reads_even_with_a_shared_address_register() {
    let shared = I::MacL {
        rm: R::R2,
        rn: R::R2,
    };
    assert_eq!(
        verify_sh4::<Sh4Pr0Sz0>(&shared, point(), |_| Some(4)).unwrap(),
        [access(Read, 4, 4), access(Read, 8, 4)]
    );
    assert_eq!(
        verify_sh4::<Sh4Pr0Sz0>(&shared, point(), |_| Some(0xffff_fffc)),
        Err(Error::Overflow)
    );
    let split = I::MacW {
        rm: R::R2,
        rn: R::R3,
    };
    assert_eq!(
        verify_sh4::<Sh4Pr0Sz0>(&split, point(), |l| Some(
            if l == L::General(G::Primary(R::R3)) {
                7
            } else {
                8
            }
        )),
        Err(Error::Misaligned {
            address: 7,
            alignment: 2
        })
    );
}

#[test]
fn rejects_cache_frames_and_non_memory_instructions() {
    for op in [
        I::Pref { rn: R::R8 },
        I::Ocbp { rn: R::R8 },
        I::MovcaL { rn: R::R8 },
        I::Tas { rn: R::R8 },
    ] {
        assert_eq!(
            verify_sh4::<Sh4Pr0Sz0>(&op, point(), |_| Some(0)),
            Err(Error::Unsupported)
        );
    }
    assert_eq!(
        verify_sh4::<Sh4Pr0Sz0>(&I::Mova { disp: 0 }, point(), |_| None),
        Err(Error::NoMemory)
    );
    assert_eq!(
        verify_sh2(&sh2::Instruction::Rte, 0x1002, |_| Some(8)),
        Err(Error::Unsupported)
    );
}

#[test]
fn sh2_uses_the_displacement_and_access_direction_in_the_decoded_word() {
    // MOV.L R2,@(12,R3)
    let store = *sh2::Sh2::decode_one(&[0x13, 0x23], &0x1002)
        .unwrap()
        .instruction();
    let verify = |start| {
        verify_sh2(&store, 0x1002, |l| {
            (l == sh2::Location::Register(sh2::Register::R3)).then_some(start)
        })
    };
    assert_eq!(verify(12).unwrap(), [access(Write, 24, 4)]);
    assert_eq!(
        verify(14),
        Err(Error::Misaligned {
            address: 26,
            alignment: 4
        })
    );
    assert_eq!(verify_sh2(&store, 1, |_| Some(8)), Err(Error::Instruction));
}

#[test]
fn index_proof_agrees_with_enumerating_the_selected_addresses() {
    for base in [0, 1, 2, 0xffff_fff0, 0xffff_fffc] {
        for stride in 1..=10 {
            for first in 0..=3 {
                for last in first..=5 {
                    for alignment in [1, 2, 4, 8] {
                        let address = |i| u64::from(base) + u64::from(i) * u64::from(stride);
                        let ok = (first..=last).all(|i| {
                            let a = address(i);
                            a + 3 <= u64::from(u32::MAX) && a % u64::from(alignment) == 0
                        });
                        let result = check_indexed(base, first..=last, stride, 4, alignment);
                        assert_eq!(result.is_ok(), ok);
                        if let Ok(s) = result {
                            assert_eq!(u64::from(s.first()), address(first));
                            assert_eq!(u64::from(s.last()), address(last) + 3);
                        }
                    }
                }
            }
        }
    }
}
