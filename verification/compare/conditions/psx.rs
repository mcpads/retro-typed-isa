//! R30xx Appendix A. BEQ reads the result of SLTIU before the slot
//! overwrites t0. LW has a separate load delay before JR.
use super::Rows;
use program_analysis::dispatch::{Error, verify_psx};
use psx_r3000a::{Instruction as I, Register as R, decode_word, encode_word};

const TARGETS: [u32; 2] = [0x8100, 0x8120];
const DEFAULT: u32 = 0x200;

fn placed(pc: u32, word: u32, want: I) -> (u32, I) {
    let op = decode_word(word, pc).unwrap();
    assert_eq!(op, want, "at {pc:#x} word {word:#x}");
    assert_eq!(encode_word(&op, pc), Ok(word));
    (pc, op)
}

pub(super) fn compare(rows: &mut Rows) {
    let data = TARGETS
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let reg = |k: u32| R::new(k as u8).unwrap();
    let branches = (0..1024)
        .map(|pair| {
            let (a, b) = (pair / 32, pair % 32);
            placed(
                4,
                0x1000_007e | (a << 21) | (b << 16),
                I::Beq {
                    rs: reg(a),
                    rt: reg(b),
                    target: DEFAULT,
                },
            )
        })
        .collect::<Vec<_>>();
    let mut admitted = 0;
    for s in 0..32 {
        for f in 0..32 {
            let mut code = [
                placed(
                    0,
                    0x2c00_0002 | (s << 21) | (f << 16),
                    I::Sltiu {
                        rs: reg(s),
                        rt: reg(f),
                        immediate: 2,
                    },
                ),
                branches[0].clone(),
                placed(
                    8,
                    0x4080 | (s << 16),
                    I::Sll {
                        rd: R::T0,
                        rt: reg(s),
                        shift: 2,
                    },
                ),
                placed(
                    12,
                    0x8d08_0400,
                    I::Lw {
                        rt: R::T0,
                        base: R::T0,
                        offset: 0x400,
                    },
                ),
                placed(16, 0, I::nop()),
                placed(20, 0x0100_0008, I::Jr { rs: R::T0 }),
                placed(24, 0, I::nop()),
            ];
            let mut accepted = Vec::new();
            for (pair, branch) in branches.iter().enumerate() {
                code[1] = branch.clone();
                match verify_psx(&code, 0x400, &data, &TARGETS, DEFAULT) {
                    Ok(d) => {
                        assert_eq!(d.selector(), reg(s));
                        assert_eq!(d.jump(), 20);
                        assert_eq!(d.cases(), TARGETS);
                        assert_eq!(d.fallback(), DEFAULT);
                        assert_eq!(
                            [0, 1, 2, u32::MAX].map(|x| d.destination(x)),
                            [TARGETS[0], TARGETS[1], DEFAULT, DEFAULT]
                        );
                        accepted.push(pair as u32);
                    }
                    Err(Error::Guard) => {}
                    Err(e) => panic!("PSX guard {s} {f} {pair} failed after admission: {e:?}"),
                }
            }
            admitted += accepted.len();
            rows.check("psx-guard", &[s, f], accepted);
        }
    }
    // Two orders, two distinct nonzero register IDs.
    assert_eq!(admitted, 2 * 31 * 30);
}
