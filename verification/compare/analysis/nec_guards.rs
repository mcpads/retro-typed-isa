//! NEC V Series and V30MZ. MOV [BX],AX at FFFF:000F crosses A19.
//! Use a separate one-byte grant for each end of the address space.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    guarded::GuardedProfile,
    memory::{Image, Policy, strings::StringProfile},
};
use v30::{
    AnalysisPoint, CodeLocation, InterruptState,
    Location::{Register16 as W, SegmentRegister as Seg},
    Register16 as R, SegmentRegister as Sreg, V30,
};
use v30mz::V30Mz;

fn observe<S: StringProfile + GuardedProfile>(
    rows: &mut Rows,
    cpu: u32,
    width: u32,
    a: u32,
    b: u32,
    opcode: u8,
    count: u32,
) {
    let mut pc = CodeLocation {
        seg: 0x1234,
        off: 0x100,
    };
    let at = AnalysisPoint::new(pc, InterruptState::Enabled);
    let mut code = Vec::new();
    let mut emit = |bytes: &[u8]| {
        let ins = S::decode_one(bytes, &pc).unwrap().into_instruction();
        assert_eq!(S::encode_one(&ins, &pc).unwrap().as_slice(), bytes);
        code.push((pc, ins));
        pc.off += bytes.len() as u16;
    };
    match width {
        8 => emit(&[0x3c, b as u8]),
        16 => emit(&[0x3d, b as u8, (b >> 8) as u8]),
        _ => unreachable!(),
    }
    emit(&[opcode, 2]);
    emit(&[0x89, 7]); // MOV [BX],AX
    emit(&[0x90]);
    let inputs = [
        (W(R::AX), a),
        (W(R::BX), 15),
        (W(R::CX), count),
        (Seg(Sreg::DS), 0xffff),
    ];
    let tracked = inputs.clone().map(|(l, _)| l);
    let base = RegisterAnalysis::<S>::analyze_with_inputs(&code, at, &tracked, &inputs).unwrap();
    let image = Image::<S>::new(&code).prepare().unwrap();
    let g = base.guarded();
    let store = (0..4)
        .find(|&i| base.graph().input_index(i) == Some(2))
        .unwrap();
    let post = g.values_after(1, &W(R::CX)).unwrap();
    assert_eq!(post.len(), 1);
    let mut obs = vec![
        g.assignments_before(1).unwrap(),
        u32::from(g.branch_taken(1).unwrap()),
        post[0],
        u32::from(g.reachable(store)),
    ];
    let grants = [
        ByteSpan::new(0xfffff, 1).unwrap(),
        ByteSpan::new(0, 1).unwrap(),
    ];
    let cert = g.certificate();
    for writable in [&grants[..1], &grants[1..], &grants[..]] {
        let policy = Policy {
            writable,
            ..Policy::default()
        };
        let ok = g.verify_memory(&policy).is_ok();
        assert_eq!(cert.check(&base, &policy).is_ok(), ok);
        assert_eq!(
            image.verify_guarded(at, &tracked, &inputs, &policy).is_ok(),
            ok
        );
        obs.push(u32::from(ok));
    }
    rows.check("nec-branch", &[cpu, width, a, b, opcode.into(), count], obs);
}

fn cases<S: StringProfile + GuardedProfile>(rows: &mut Rows, cpu: u32) {
    for (width, sign) in [(8, 0x80), (16, 0x8000)] {
        for (a, b) in [
            (0, 0),
            (1, 0),
            (3, 0),
            (sign, 0),
            (sign, sign - 1),
            (sign - 1, sign),
            (0, 2 * sign - 1),
            (2 * sign - 1, 1),
        ] {
            for opcode in 0x70..=0x7f {
                observe::<S>(rows, cpu, width, a, b, opcode, 9);
            }
        }
    }
    for a in [0, 1] {
        for n in [0, 1, 2, 256, 65535] {
            for op in 0xe0..=0xe3 {
                observe::<S>(rows, cpu, 8, a, 0, op, n);
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    cases::<V30>(rows, 0);
    cases::<V30Mz>(rows, 1);
}
