//! NEC U10082E, Tables 5-9, 5-10 and Appendix B. CMP r2,r1,
//! CMP imm5,r1 or LDSR r1,PSW precedes SETF and a branch over ST.W.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{Image, Policy},
};
use typed_isa_core::TypedIsa;
use v810::{Location::Register as Gpr, Register, V810};

fn observe(rows: &mut Rows, op: u32, a: u32, b: u32) {
    let first = match op {
        0x1c => 0x7025,
        3 => 0x0c22,
        0x13 => 0x4c20 | b as u16,
        _ => unreachable!(),
    };
    let tracked = [1, 2, 3, 4].map(|n| Gpr(Register::new(n).unwrap()));
    let input = [(tracked[0], a), (tracked[1], b), (tracked[3], 0x2000)];
    for imm in 0..32u16 {
        let cc = imm & 15;
        let mut code = Vec::new();
        let mut pc = 0x1000;
        let mut emit = |bytes: &[u8]| {
            let op = V810::decode_one(bytes, &pc).unwrap().into_instruction();
            assert_eq!(V810::encode_one(&op, &pc).unwrap().as_slice(), bytes);
            code.push((pc, op));
            pc += bytes.len() as u32;
        };
        emit(&first.to_le_bytes());
        emit(&(0x4860 | imm).to_le_bytes());
        emit(&(0x8006 | cc << 9).to_le_bytes());
        emit(&[0x64, 0xdc, 0, 0]);
        emit(&[0, 0x9a]);

        let base =
            RegisterAnalysis::<V810>::analyze_with_inputs(&code, 0x1000, &tracked, &input).unwrap();
        let image = Image::<V810>::new(&code).prepare().unwrap();
        let g = base.guarded();
        let index = |n| (0..code.len()).find(|&i| base.graph().input_index(i) == Some(n));
        let setf = index(1).unwrap();
        let branch = index(2).unwrap();
        let result = g.values_after(setf, &tracked[2]).unwrap();
        assert_eq!(result.len(), 1);
        let falls = index(3).is_some_and(|i| g.reachable(i));
        let taken = match cc {
            // BR and NOP have just one structural successor.
            5 | 13 => {
                assert_eq!(g.branch_taken(branch), None);
                cc == 5
            }
            _ => g.branch_taken(branch).unwrap(),
        };
        let mut obs = vec![
            g.assignments_before(setf).unwrap(),
            result[0],
            g.assignments_before(branch).unwrap(),
            u32::from(taken),
            u32::from(falls),
        ];
        let cert = g.certificate();
        for width in [3, 4] {
            let policy = Policy {
                writable: &[ByteSpan::new(0x2000, width).unwrap()],
                ..Policy::default()
            };
            let ok = g.verify_memory(&policy).is_ok();
            assert_eq!(cert.check(&base, &policy).is_ok(), ok);
            assert_eq!(
                image
                    .verify_guarded(0x1000, &tracked, &input, &policy)
                    .is_ok(),
                ok
            );
            obs.push(u32::from(ok));
        }
        rows.check("v810-branch", &[op, a, b, imm.into()], obs);
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for psw in 0..16 {
        observe(rows, 0x1c, psw, 0);
    }
    let s = 0x8000_0000;
    let m = u32::MAX;
    for (a, b) in [
        (0, 0),
        (1, 0),
        (0, 1),
        (s, 0),
        (s, s - 1),
        (s - 1, s),
        (0, m),
        (m, 1),
    ] {
        observe(rows, 3, a, b);
    }
    for (a, b) in [(0, 16), (s, 15), (s - 1, 31), (m, 31)] {
        observe(rows, 0x13, a, b);
    }
}
