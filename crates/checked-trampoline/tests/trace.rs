//! Small boundary records with independently specified failure cases.
use checked_trampoline::{
    Hook,
    trace::{Mismatch, NativeRegisters, Run, Sample, V30Registers},
};
use v30::{
    AnalysisPoint, CodeLocation, Instruction, InterruptState, Location, Operand, Register16, V30,
};
use w65c816 as w;

fn v30_point(off: u16) -> AnalysisPoint {
    AnalysisPoint::new(CodeLocation { seg: 0x1000, off }, InterruptState::Enabled)
}

#[test]
fn output_requires_authorization_and_an_exact_expectation() {
    let cx = Location::Register16(Register16::CX);
    let h = Hook::<V30> {
        entry: v30_point(0),
        trampoline: v30_point(32),
        original: &[0xb8, 8, 0, 0x90],
        free: &[0xff; 16],
        payload: &[Instruction::Mov {
            dest: Operand::Reg16(Register16::CX),
            src: Operand::Imm16(40),
        }],
        outputs: std::slice::from_ref(&cx),
        stack_budget: 2,
        entries: &[],
        retained: &[],
    };
    let sample = |off, bytes: &[u8], ax, cx, called| Sample::<V30> {
        pc: v30_point(off).location,
        bytes: bytes.to_vec(),
        registers: V30Registers {
            general: [ax, cx, 0, 0, 0, 0, 0],
            segments: [0x2000, 0, 0],
            flags: 0x202,
        },
        sp: if called { 0xffe } else { 0x1000 },
        stack: if called { vec![3, 0] } else { vec![] },
    };
    let a = [
        sample(0, &h.original[..3], 0, 0, false),
        sample(3, &[0x90], 8, 0, false),
        sample(4, &[], 8, 0, false),
    ];
    let b = [
        sample(0, &[0xe8, 0x1d, 0], 0, 0, false),
        sample(32, &[0xb9, 40, 0], 0, 0, true),
        sample(35, &[0xb8, 8, 0], 0, 40, true),
        sample(38, &[0x90], 8, 40, true),
        sample(39, &[0xc3], 8, 40, true),
        sample(3, &[0x90], 8, 40, false),
        sample(4, &[], 8, 40, false),
    ];
    let check = |input: &[Sample<V30>], output: &[Sample<V30>], expected: &[_]| {
        h.compare(|a| a.linear(), |_| None, input, output, expected)
    };
    let expected = [(cx.clone(), 40)];
    check(&a, &b, &expected).unwrap();
    assert!(matches!(
        check(&a, &b, &[]),
        Err(Mismatch::Resume(_, 0, 40))
    ));
    assert!(matches!(
        check(&a, &b, &[(cx.clone(), 41)]),
        Err(Mismatch::Resume(_, 41, 40))
    ));
    assert!(matches!(
        check(&a, &b, &[(cx.clone(), 40), (cx.clone(), 40)]),
        Err(Mismatch::Output(_))
    ));
    assert!(matches!(
        check(&a, &b, &[(Location::Flags, 0x202)]),
        Err(Mismatch::Output(_))
    ));
    assert!(matches!(
        check(&a, &b[..5], &expected),
        Err(Mismatch::Sample(Run::Hooked, 5, _))
    ));
    let mut changed = a.clone();
    changed[0].registers.general[0] = 123;
    assert!(matches!(
        check(&changed, &b, &expected),
        Err(Mismatch::Entry)
    ));
    let mut bad = b.clone();
    bad[5].pc.off = 4;
    assert!(matches!(
        check(&a, &bad, &expected),
        Err(Mismatch::Sample(Run::Hooked, 5, _))
    ));
    let mut bad = b.clone();
    bad[1].registers.flags ^= 1;
    assert!(matches!(
        check(&a, &bad, &expected),
        Err(Mismatch::Sample(Run::Hooked, 1, _))
    ));
    let mut bad = a.clone();
    bad[0].bytes[1] = 9;
    assert!(matches!(
        check(&bad, &b, &expected),
        Err(Mismatch::Sample(Run::Original, 0, _))
    ));
}

type Native = w::W65C816M8X16;

#[test]
fn long_call_checks_bank_width_saved_word_flags_and_restoration() {
    let point =
        |bank, pc| w::AnalysisPoint::new(w::CodeLocation::new(bank, pc), w::CpuMode::NATIVE_M8_X16);
    let i = |m| w::Instruction::new(m, w::AddressingMode::Implied, w::Operand::None);
    let h = Hook::<Native> {
        entry: point(0x80, 0x1000),
        trampoline: point(0x81, 0x8000),
        original: &[0xa9, 1, 0xea, 0xea],
        free: &[0xea; 32],
        payload: &[
            i(w::Mnemonic::Phx),
            i(w::Mnemonic::Inx),
            i(w::Mnemonic::Plx),
        ],
        stack_budget: 5,
        entries: &[],
        retained: &[],
        outputs: &[],
    };
    let sample = |bank, pc, bytes: &[u8], c, x, p, stack: &[u8]| Sample::<Native> {
        pc: w::CodeLocation::new(bank, pc),
        bytes: bytes.to_vec(),
        registers: NativeRegisters {
            c,
            x,
            y: 0x1234,
            d: 0,
            dbr: 0,
            p,
            e: false,
        },
        sp: 0x1fff - stack.len() as u16,
        stack: stack.to_vec(),
    };
    let frame = &[3, 0x10, 0x80];
    let saved = &[0, 0, 3, 0x10, 0x80];
    let a = [
        sample(0x80, 0x1000, &[0xa9, 1], 0x5500, 0, 0x20, &[]),
        sample(0x80, 0x1002, &[0xea], 0x5501, 0, 0x20, &[]),
        sample(0x80, 0x1003, &[0xea], 0x5501, 0, 0x20, &[]),
        sample(0x80, 0x1004, &[], 0x5501, 0, 0x20, &[]),
    ];
    let b = [
        sample(0x80, 0x1000, &[0x22, 0, 0x80, 0x81], 0x5500, 0, 0x20, &[]),
        sample(0x81, 0x8000, &[0xda], 0x5500, 0, 0x20, frame),
        sample(0x81, 0x8001, &[0xe8], 0x5500, 0, 0x20, saved),
        sample(0x81, 0x8002, &[0xfa], 0x5500, 1, 0x20, saved),
        sample(0x81, 0x8003, &[0xa9, 1], 0x5500, 0, 0x22, frame),
        sample(0x81, 0x8005, &[0xea], 0x5501, 0, 0x20, frame),
        sample(0x81, 0x8006, &[0xea], 0x5501, 0, 0x20, frame),
        sample(0x81, 0x8007, &[0x6b], 0x5501, 0, 0x20, frame),
        a[3].clone(),
    ];
    let check = |s: &[_]| h.compare(|a| *a, |_| None, &a, s, &[]);
    check(&b).unwrap();
    for (index, mutate) in [
        (
            1,
            (|s: &mut Sample<Native>| s.stack[2] ^= 1) as fn(&mut Sample<Native>),
        ),
        (2, |s| s.stack[1] = 1),
        (3, |s| s.sp += 1),
        (4, |s| s.registers.x = 1),
        (5, |s| s.registers.c ^= 0x100),
        (6, |s| s.registers.p ^= 0x20),
        (7, |s| s.registers.e = true),
        (8, |s| s.pc = w::CodeLocation::new(0x81, 0x1004)),
    ] {
        let mut bad = b.clone();
        mutate(&mut bad[index]);
        assert!(matches!(
            check(&bad),
            Err(Mismatch::Sample(Run::Hooked, _, _))
        ));
    }
    let mut bad = b.clone();
    for s in &mut bad[5..] {
        s.registers.p ^= 2;
    }
    assert!(matches!(check(&bad), Err(Mismatch::Resume(_, 0, 1))));
}
