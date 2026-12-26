//! AND can only set bits selected by both operands. Compute the image
//! directly over all possible low bytes, independently of the analyzer.
//! MIPS32 Vol II AND/ANDI, ARM DDI 0100I A4/A7, SH-2/SH-4 AND.
use allegrex::{
    Allegrex, AnalysisPoint, GeneralRegister as R, Location::GeneralRegister as G, VfpuPrefixState,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Policy, Reason, Violation},
};
use psx_r3000a::{Location::Gpr, PsxR3000A, Register as P};

const ENTRY: AnalysisPoint = AnalysisPoint::new(0x1000, VfpuPrefixState::inactive());

fn outputs(mask: u32) -> Vec<u32> {
    let mut values: Vec<_> = (0..256).map(|input| input & mask).collect();
    values.sort_unstable();
    values.dedup();
    values
}

#[test]
fn all_byte_masks_use_only_bits_from_the_immediate() {
    for mask in 0..256 {
        let expected = outputs(mask);
        let word = 0x3088_0000 | mask; // ANDI t0,a0,mask
        let psp = RegisterAnalysis::<Allegrex>::analyze(
            &[(0x1000, allegrex::decode_word(word, 0x1000).unwrap())],
            ENTRY,
            &[G(R::T0)],
        )
        .unwrap();
        let ps1 = RegisterAnalysis::<PsxR3000A>::analyze(
            &[(0x1000, psx_r3000a::decode_word(word, 0x1000).unwrap())],
            0x1000,
            &[Gpr(P::T0)],
        )
        .unwrap();
        assert_eq!(
            psp.values_after(0, &G(R::T0)),
            Some(expected.as_slice()),
            "PSP {mask:#x}"
        );
        assert_eq!(
            ps1.values_after(0, &Gpr(P::T0)),
            Some(expected.as_slice()),
            "PS1 {mask:#x}"
        );

        let word = 0xc900 | mask as u16; // AND #imm,R0
        let r = sh2::Location::Register(sh2::Register::R0);
        let s = RegisterAnalysis::<sh2::Sh2>::analyze(
            &[(0x1000, sh2::decode_word(word).unwrap())],
            0x1000,
            &[r],
        )
        .unwrap();
        assert_eq!(
            s.values_after(0, &r),
            Some(expected.as_slice()),
            "SH2 {mask:#x}"
        );
        use sh4::{FloatBank, GeneralRegisterBank as Bank, Sh4Pr0Sz0 as Cpu};
        for bank in [Bank::Primary, Bank::Banked] {
            let at = sh4::AnalysisPoint::for_profile::<Cpu>(0x1000, bank, FloatBank::Primary);
            let r = sh4::Location::General(at.general_register(sh4::Register::R0));
            let s = RegisterAnalysis::<Cpu>::analyze(
                &[(0x1000, sh4::decode_word(word, at.fpscr.unwrap()).unwrap())],
                at,
                &[r],
            )
            .unwrap();
            assert_eq!(
                s.values_after(0, &r),
                Some(expected.as_slice()),
                "SH4 {bank:?} {mask:#x}"
            );
        }
    }
}

#[test]
fn rotated_arm_immediates_and_thumb_register_masks_do_not_fill_holes() {
    use arm7tdmi::{AnalysisPoint as Point, ProcessorMode::Irq};
    let arm = Point::arm(0x1000, Irq);
    let thumb = Point::thumb(0x1000, Irq);
    let r = |n| {
        arm7tdmi::Location::Register(arm.register_location(arm7tdmi::Register::new(n).unwrap()))
    };
    for mask in 0..256 {
        let expected = outputs(mask);
        macro_rules! verify {
            ($isa:ident, $arm:ty, $thumb:ty) => {{
                // AND r2,r2,#(imm ROR 8)
                let word = 0xe202_2400 | mask;
                let a = RegisterAnalysis::<$arm>::analyze(
                    &[(0x1000, $isa::decode_arm_bytes(&word.to_le_bytes()).unwrap())],
                    arm,
                    &[r(2)],
                )
                .unwrap();
                let upper: Vec<_> = expected.iter().map(|v| v << 24).collect();
                assert_eq!(
                    a.values_after(0, &r(2)),
                    Some(upper.as_slice()),
                    "ARM {mask:#x}"
                );
                // AND r2,r3
                let t = RegisterAnalysis::<$thumb>::analyze_with_inputs(
                    &[(
                        0x1000,
                        $isa::decode_thumb_bytes(&0x401au16.to_le_bytes()).unwrap(),
                    )],
                    thumb,
                    &[r(2), r(3)],
                    &[(r(3), mask)],
                )
                .unwrap();
                assert_eq!(
                    t.values_after(0, &r(2)),
                    Some(expected.as_slice()),
                    "Thumb {mask:#x}"
                );
            }};
        }
        verify!(arm7tdmi, arm7tdmi::Arm7TdmiArm, arm7tdmi::Arm7TdmiThumb);
        verify!(arm946e_s, arm946e_s::Arm946EsArm, arm946e_s::Arm946EsThumb);
    }
}

#[test]
fn a_sparse_word_offset_neither_touches_the_gap_nor_hides_the_last_byte() {
    // ANDI t0,a0,0x18 / SW zero,0(t0)
    let words = [0x3088_0018, 0xad00_0000];
    let code = [(0x1000, words[0]), (0x1004, words[1])]
        .map(|(pc, w)| (pc, allegrex::decode_word(w, pc).unwrap()));
    let f = RegisterAnalysis::<Allegrex>::analyze(&code, ENTRY, &[G(R::T0)]).unwrap();
    let regions = [0, 8, 16, 24].map(|base| ByteSpan::new(base, 4).unwrap());
    let policy = Policy {
        writable: &regions,
        ..Policy::default()
    };
    for address in 0..32 {
        let result = f.verify_memory(&Policy {
            protected: &[ByteSpan::new(address, 1).unwrap()],
            ..policy
        });
        if address % 8 < 4 {
            assert_eq!(
                result,
                Err(Violation::Operand {
                    input: 1,
                    operand: 0,
                    kind: typed_isa_core::AccessKind::Write,
                    reason: Reason::Protected { region: 0, address },
                })
            );
        } else {
            assert_eq!(result, Ok(()));
        }
    }
}

#[test]
fn register_masks_respect_the_choice_bound_and_each_input_binding() {
    // AND t0,a0,a1 / SW zero,0(t0)
    let code = [(0x1000, 0x0085_4024), (0x1004, 0xad00_0000)]
        .map(|(pc, w)| (pc, allegrex::decode_word(w, pc).unwrap()));
    let analyze = |inputs: &[_]| {
        RegisterAnalysis::<Allegrex>::analyze_with_inputs(
            &code,
            ENTRY,
            &[G(R::T0), G(R::A0), G(R::A1)],
            inputs,
        )
        .unwrap()
    };
    let g = G(R::T0);
    for reg in [R::A0, R::A1] {
        let a = analyze(&[(G(reg), 0xff00_0000)]);
        let expect: Vec<_> = (0..=255).map(|n| n << 24).collect();
        assert_eq!(a.values_before(1, &g), Some(expect.as_slice()));
        let b = analyze(&[(G(reg), 0xff80_0000)]);
        assert_eq!(b.values_before(1, &g), None);
        assert_eq!(
            b.memory_cases(1).unwrap().alternatives()[0][0].bytes,
            Err(Error::Unresolved)
        );
    }
    let c = analyze(&[(G(R::A0), 0x18), (G(R::A1), 0x0c)]);
    assert_eq!(c.values_before(1, &g), Some(&[8][..]));
    // When both inputs have finite choices, AND the actual values. The
    // first mask does not authorize treating all its submasks as reachable.
    let pair = [
        (0x1000, 0x3404_0010),
        (0x1004, 0x50c0_0001),
        (0x1008, 0x3404_0018),
        (0x100c, 0x0085_4024),
    ]
    .map(|(pc, w)| (pc, allegrex::decode_word(w, pc).unwrap()));
    let f = RegisterAnalysis::<Allegrex>::analyze_with_inputs(
        &pair,
        ENTRY,
        &[g, G(R::A0), G(R::A1)],
        &[(G(R::A1), 0x18)],
    )
    .unwrap();
    assert_eq!(f.values_after(3, &g), Some(&[16, 24][..]));
}

#[test]
fn a_register_mask_uses_the_selected_bank_and_shifted_operand() {
    use arm7tdmi::{
        AnalysisPoint as At, Arm7TdmiArm,
        Location::Register,
        ProcessorMode::{Fiq, System},
    };
    let f = At::arm(0x1000, Fiq);
    let g = At::arm(0x1000, System);
    let loc = |p: At, n| Register(p.register_location(arm7tdmi::Register::new(n).unwrap()));
    let dest = loc(f, 2);
    let bank = loc(f, 8);
    let user = loc(g, 8);
    let amount = loc(f, 3);
    // AND r2,r1,r8,LSL r3. Only the low byte of r3 is a shift amount.
    let ins = arm7tdmi::decode_arm_bytes(&0xe001_2318u32.to_le_bytes()).unwrap();
    for (entry, values) in [(f, &[0, 8, 16, 24][..]), (g, &[0, 32, 128, 160][..])] {
        let a = RegisterAnalysis::<Arm7TdmiArm>::analyze_with_inputs(
            &[(0x1000, ins)],
            entry,
            &[bank, user, amount, dest],
            &[(bank, 3), (user, 0x14), (amount, 0x103)],
        )
        .unwrap();
        assert_eq!(a.values_after(0, &dest), Some(values));
    }
    // ANDNE can also leave the old, unknown destination untouched.
    let ins = arm7tdmi::decode_arm_bytes(&0x1001_2318u32.to_le_bytes()).unwrap();
    let a = RegisterAnalysis::<Arm7TdmiArm>::analyze_with_inputs(
        &[(0x1000, ins)],
        f,
        &[bank, amount, dest],
        &[(bank, 3), (amount, 3)],
    )
    .unwrap();
    assert_eq!(a.values_after(0, &dest), None);

    // AND R1,R2. SH4 banked R1 and primary R1 intentionally differ.
    use sh4::{FloatBank, GeneralRegisterBank as Bank, Sh4Pr0Sz0 as Cpu};
    let p = sh4::AnalysisPoint::for_profile::<Cpu>(0x1000, Bank::Primary, FloatBank::Primary);
    let b = sh4::AnalysisPoint::for_profile::<Cpu>(0x1000, Bank::Banked, FloatBank::Primary);
    let p1 = sh4::Location::General(p.general_register(sh4::Register::R1));
    let b1 = sh4::Location::General(b.general_register(sh4::Register::R1));
    for (at, mask) in [(p, 0x14), (b, 0x18)] {
        let to = sh4::Location::General(at.general_register(sh4::Register::R2));
        let ins = sh4::decode_word(0x2219, at.fpscr.unwrap()).unwrap();
        let a = RegisterAnalysis::<Cpu>::analyze_with_inputs(
            &[(0x1000, ins)],
            at,
            &[p1, b1, to],
            &[(p1, 0x14), (b1, 0x18)],
        )
        .unwrap();
        assert_eq!(a.values_after(0, &to), Some(outputs(mask).as_slice()));
    }
    let r1 = sh2::Location::Register(sh2::Register::R1);
    let r2 = sh2::Location::Register(sh2::Register::R2);
    let s = RegisterAnalysis::<sh2::Sh2>::analyze_with_inputs(
        &[(0x1000, sh2::decode_word(0x2219).unwrap())],
        0x1000,
        &[r1, r2],
        &[(r1, 0x18)],
    )
    .unwrap();
    assert_eq!(s.values_after(0, &r2), Some(outputs(0x18).as_slice()));

    let t0 = Gpr(P::T0);
    let ps = RegisterAnalysis::<PsxR3000A>::analyze_with_inputs(
        &[(
            0x1000,
            psx_r3000a::decode_word(0x0085_4024, 0x1000).unwrap(),
        )],
        0x1000,
        &[t0, Gpr(P::A1)],
        &[(Gpr(P::A1), 0x18)],
    )
    .unwrap();
    assert_eq!(ps.values_after(0, &t0), Some(outputs(0x18).as_slice()));
}
