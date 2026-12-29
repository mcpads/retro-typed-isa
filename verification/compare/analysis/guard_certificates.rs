//! Hand-propose the arrivals for DJNZ -2 / LD (8000h),A. No producer run.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    guarded::{GuardedCertificate, GuardedState},
    memory::Policy,
};
use z80::{ByteRegister::B, Location::ByteRegister, Z80};

pub(super) fn compare(rows: &mut Rows) {
    let r = ByteRegister(B);
    let decode = |bytes: &[u8]| z80::decode_bytes(bytes).unwrap().into_instruction();
    let code = [(0, decode(&[0x10, 0xfe])), (2, decode(&[0x32, 0, 128]))];
    let allowed = [ByteSpan::new(0x8000, 1).unwrap()];
    let group = |count: u8, cell: Option<Vec<u32>>| {
        (0..count)
            .map(|flags| GuardedState {
                flags,
                pending: None,
                values: vec![cell.clone()],
            })
            .collect()
    };
    for n in [1, 2, 3] {
        let base = RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0, &[r], &[(r, n)]).unwrap();
        for grant in [0, 1] {
            let policy = Policy {
                writable: if grant == 1 { &allowed } else { &[] },
                ..Policy::default()
            };
            for change in 0..9 {
                let mut initial = Some((1..=n).collect());
                let mut end = Some(vec![0]);
                match change {
                    2 => initial = Some(vec![5]),
                    3 => initial = Some((2..=n.max(2)).collect()),
                    4 => end = Some(vec![1]),
                    5 => end = None,
                    6 => initial = None,
                    7 => {
                        end = None;
                        initial = None;
                    }
                    8 if n == 3 => initial = Some(vec![1, 3]),
                    _ => {}
                }
                let cert = GuardedCertificate {
                    states: vec![
                        group(if change == 1 { 15 } else { 16 }, initial),
                        group(16, end),
                    ],
                };
                let ok = cert.check(&base, &policy).is_ok();
                rows.check("guardClaims", &[n, grant, change], [u32::from(ok)]);
            }
        }
    }
}
