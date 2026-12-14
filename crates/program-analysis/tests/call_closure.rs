//! A finite reference for contract composition. Two possible leaf results,
//! two successive interfaces, a caller bound and four candidate link words.
//! Each callee is entitled to its entire argument area and each caller has
//! to handle every declared result, even if this body produces fewer values.

use program_analysis::{RegisterValue::UnsignedRange, calls::*};
use psx_r3000a::{Instruction as I, Location::Gpr, Register as R};

fn accepts(outputs: [u32; 2], limit: [u32; 3], link: i16, bytes: u32) -> bool {
    let make = |n| I::Addiu {
        rt: R::V0,
        rs: R::ZERO,
        immediate: n as i16,
    };
    let ret = I::Jr { rs: R::RA };
    let caller = [
        (
            0,
            I::Addiu {
                rt: R::SP,
                rs: R::SP,
                immediate: -16,
            },
        ),
        (
            4,
            I::Sw {
                rt: R::RA,
                base: R::SP,
                offset: link,
            },
        ),
        (8, I::Jal { target: 64 }),
        (12, I::nop()),
        (16, I::Jal { target: 96 }),
        (
            20,
            I::Addu {
                rd: R::A0,
                rs: R::V0,
                rt: R::ZERO,
            },
        ),
        (
            24,
            I::Lw {
                rt: R::RA,
                base: R::SP,
                offset: link,
            },
        ),
        (
            28,
            I::Addiu {
                rt: R::V0,
                rs: R::V0,
                immediate: 1,
            },
        ),
        (32, ret.clone()),
        (
            36,
            I::Addiu {
                rt: R::SP,
                rs: R::SP,
                immediate: 16,
            },
        ),
    ];
    let first = [
        (
            64,
            I::Bne {
                rs: R::T0,
                rt: R::ZERO,
                target: 80,
            },
        ),
        (68, I::nop()),
        (72, ret.clone()),
        (76, make(outputs[0])),
        (80, ret.clone()),
        (84, make(outputs[1])),
    ];
    let second = [
        (96, ret),
        (
            100,
            I::Sll {
                rd: R::V0,
                rt: R::A0,
                shift: 1,
            },
        ),
    ];
    let output = |max| (Gpr(R::V0), UnsignedRange { min: 0, max });
    verify_psx(
        &[
            Function::new(
                0,
                &caller,
                Contract {
                    returns: &[output(2 * limit[2] + 1)],
                    ..Default::default()
                },
            ),
            Function::new(
                64,
                &first,
                Contract {
                    stack_arguments: bytes,
                    returns: &[output(limit[0])],
                    ..Default::default()
                },
            ),
            Function::new(
                96,
                &second,
                Contract {
                    requires: &[(Gpr(R::A0), 0..=limit[1])],
                    returns: &[output(2 * limit[1])],
                    ..Default::default()
                },
            ),
        ],
        8,
        |_| false,
    )
    .is_ok()
}

#[test]
fn compose_every_three_value_interface_and_link_placement() {
    // 3^5 choices of results and interface limits x 4 words x 3 areas.
    for n in 0..3u32.pow(5) {
        let [a, b, x, y, z] = std::array::from_fn(|i| n / 3u32.pow(i as u32) % 3);
        for link in [0, 4, 8, 12] {
            for bytes in [0, 8, 16] {
                let expected = [a, b].iter().all(|v| *v <= x)
                    && (0..=x).all(|v| v <= y)
                    && (0..=2 * y).all(|v| (1..=2 * z + 1).contains(&(v + 1)))
                    && (0..bytes).all(|i| !(link..link + 4).contains(&(i as i16)));
                assert_eq!(
                    accepts([a, b], [x, y, z], link, bytes),
                    expected,
                    "leaf {a} or {b}, bounds {x}/{y}/{z}, link {link}, lent bytes {bytes}"
                );
            }
        }
    }
}
