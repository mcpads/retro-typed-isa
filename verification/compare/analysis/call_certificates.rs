//! Independent proposals including wrong peaks with internally consistent
//! parent/child sums. No solver result supplies the candidate values.
use super::Rows;
use program_analysis::frames::{Call, CallCertificate, Contract, StackClaim, z80::certify};
use z80::{Instruction::*, StackRegister::Bc};

pub(super) fn compare(rows: &mut Rows) {
    let calls = [1, 3].map(|input| Call {
        input,
        target: 0x2000,
        returns: (),
        preserves: &[],
    });
    let contract = Contract {
        alignment: 2,
        returns: (),
        preserves: &[],
        calls: &[],
    };
    let routines = [
        certify(
            &[
                (0, Push(Bc)),
                (1, z80::Instruction::Call(0x2000)),
                (4, Pop(Bc)),
                (5, z80::Instruction::Call(0x2000)),
                (8, Ret),
            ],
            0,
            &Contract {
                calls: &calls,
                ..contract
            },
        )
        .unwrap(),
        certify(
            &[
                (0x2000, Push(Bc)),
                (0x2001, Push(Bc)),
                (0x2002, Pop(Bc)),
                (0x2003, Pop(Bc)),
                (0x2004, Ret),
            ],
            0x2000,
            &contract,
        )
        .unwrap(),
    ];
    for root in [4, 6, 8, 10, 12] {
        for child in [2, 4, 6] {
            for height in [0, 1, 9] {
                let cert = CallCertificate {
                    claims: vec![
                        StackClaim {
                            peak: root,
                            rank: height as usize,
                        },
                        StackClaim {
                            peak: child,
                            rank: 0,
                        },
                    ],
                };
                rows.check(
                    "callClaims",
                    &[root, child, height],
                    [u32::from(cert.check(&routines).is_ok())],
                );
            }
        }
    }
}
