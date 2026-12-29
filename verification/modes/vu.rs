//! VU User's Manual 6.0 pp. 234–323. dest is a bit set ordered
//! XYZW (8,4,2,1). bc, fsf and ftf are indices ordered XYZW (0,1,2,3).
//! See also pp. 169/174 for ILWR's one-hot destination vs ISWR's mask.
use super::check;
use super::mips::{PC, primary, relative};
use r5900::{
    self as v,
    InstructionForm::{self as Form, *},
    Operands as O, R5900, VectorFloatingRegister as F, VectorIntegerRegister as V,
    VectorLane::{self as L, *},
};
use typed_isa_core::TypedIsa;

fn vi(n: u32) -> Option<V> {
    (n < 16).then(|| V::new(n as u8).unwrap())
}

fn lane(n: u32) -> L {
    [X, Y, Z, W][n as usize]
}

fn transfer(s: u32, t: u32, low: u16) -> Option<(Form, O)> {
    if s == 8 && t < 4 {
        return Some((
            [Bc2f, Bc2t, Bc2fl, Bc2tl][t as usize],
            O::Branch {
                target: relative(low),
            },
        ));
    }
    if low % 2048 >= 2 {
        return None;
    }
    let general = v::GeneralRegister::new(t as u8).unwrap();
    let interlock = if low % 2 == 0 {
        v::VectorInterlock::Without
    } else {
        v::VectorInterlock::With
    };
    let n = (low / 2048) as u8;
    // §5.1.3. Take the union of permitted directions for stopped and
    // running VU0. No transfer to or from one of the five reserved slots.
    match s {
        1 | 5 => Some((
            if s == 1 { Qmfc2 } else { Qmtc2 },
            O::VectorFloatingTransfer {
                general,
                vector: F::new(n).unwrap(),
                interlock,
            },
        )),
        2 | 6
            if !matches!(n, 19 | 23..=25 | 30)
                && !matches!((s, n), (2, 31) | (6, 17 | 26 | 29)) =>
        {
            let control = v::VectorControlRegister::new(n).unwrap();
            Some((
                if s == 2 { Cfc2 } else { Ctc2 },
                O::VectorControlTransfer {
                    general,
                    control,
                    interlock,
                },
            ))
        }
        _ => None,
    }
}

fn expected(mask: u32, t: u32, s: u32, d: u32, op: u32) -> Option<(Form, O)> {
    let destination_mask = v::VectorDestinationMask::new(mask as u8).unwrap();
    let left = F::new(s as u8).unwrap();
    let right = F::new(t as u8).unwrap();
    let destination = F::new(d as u8).unwrap();
    let broadcast = lane(op % 4);
    let three = |form| {
        (
            form,
            O::VectorThree {
                destination_mask,
                destination,
                left,
                right,
            },
        )
    };
    let two = |form| {
        (
            form,
            O::VectorTwo {
                destination_mask,
                destination: right,
                source: left,
            },
        )
    };
    let pair = |form| {
        (
            form,
            O::VectorAccumulatorPair {
                destination_mask,
                left,
                right,
            },
        )
    };
    let source = |form| {
        (
            form,
            O::VectorAccumulatorSource {
                destination_mask,
                source: left,
            },
        )
    };
    Some(match op {
        0..=27 => {
            let form =
                [VaddBc, VsubBc, VmaddBc, VmsubBc, VmaxBc, VminiBc, VmulBc][(op / 4) as usize];
            (
                form,
                O::VectorBroadcast {
                    destination_mask,
                    destination,
                    left,
                    right,
                    broadcast,
                },
            )
        }
        28..=39 if t == 0 => {
            let form = [
                VmulQ, VmaxI, VmulI, VminiI, VaddQ, VmaddQ, VaddI, VmaddI, VsubQ, VmsubQ, VsubI,
                VmsubI,
            ][(op - 28) as usize];
            (
                form,
                O::VectorTwo {
                    destination_mask,
                    destination,
                    source: left,
                },
            )
        }
        40 => three(Vadd),
        41 => three(Vmadd),
        42 => three(Vmul),
        43 => three(Vmax),
        44 => three(Vsub),
        45 => three(Vmsub),
        46 if mask == 14 => (
            Vopmsub,
            O::VectorThreeXyz {
                destination,
                left,
                right,
            },
        ),
        47 => three(Vmini),
        48 | 49 | 52 | 53 if mask == 0 => {
            let form = match op {
                48 => Viadd,
                49 => Visub,
                52 => Viand,
                53 => Vior,
                _ => unreachable!(),
            };
            (
                form,
                O::VectorIntegerThree {
                    destination: vi(d)?,
                    left: vi(s)?,
                    right: vi(t)?,
                },
            )
        }
        50 if mask == 0 => {
            let i = if d < 16 { d as i8 } else { d as i8 - 32 };
            (
                Viaddi,
                O::VectorIntegerImmediate {
                    destination: vi(t)?,
                    source: vi(s)?,
                    immediate: v::VectorImmediate5::new(i).unwrap(),
                },
            )
        }
        56 if mask == 0 => {
            let n = (t * 1024 + s * 32 + d) * 8;
            (
                Vcallms,
                O::VectorMicroCall {
                    target: v::VectorMicroAddress::new(n).unwrap(),
                },
            )
        }
        57 if mask == 0 && t == 0 && s == 27 && d == 0 => (Vcallmsr, O::None),
        // The fd slot extends the opcode on MacroOP forms ending 1111xx.
        60..=63 => match (d, op % 4) {
            (0..=3 | 6, _) => {
                let form = match d {
                    0 => VaddaBc,
                    1 => VsubaBc,
                    2 => VmaddaBc,
                    3 => VmsubaBc,
                    6 => VmulaBc,
                    _ => unreachable!(),
                };
                (
                    form,
                    O::VectorAccumulatorBroadcast {
                        destination_mask,
                        left,
                        right,
                        broadcast,
                    },
                )
            }
            (4, n) => two([Vitof0, Vitof4, Vitof12, Vitof15][n as usize]),
            (5, n) => two([Vftoi0, Vftoi4, Vftoi12, Vftoi15][n as usize]),
            (7, 0) if t == 0 => source(VmulaQ),
            (7, 1) => two(Vabs),
            (7, 2) if t == 0 => source(VmulaI),
            (7, 3) if mask == 14 => (Vclip, O::VectorPairXyz { left, right }),
            (8, n) if t == 0 => source([VaddaQ, VmaddaQ, VaddaI, VmaddaI][n as usize]),
            (9, n) if t == 0 => source([VsubaQ, VmsubaQ, VsubaI, VmsubaI][n as usize]),
            (10, 0) => pair(Vadda),
            (10, 1) => pair(Vmadda),
            (10, 2) => pair(Vmula),
            (11, 0) => pair(Vsuba),
            (11, 1) => pair(Vmsuba),
            (11, 2) if mask == 14 => (Vopmula, O::VectorPairXyz { left, right }),
            (11, 3) if mask | t | s == 0 => (Vnop, O::None),
            (12, 0) => two(Vmove),
            (12, 1) => two(Vmr32),
            (13, n) => {
                let form = [Vlqi, Vsqi, Vlqd, Vsqd][n as usize];
                let (vector, base) = if n % 2 == 0 {
                    (right, vi(s)?)
                } else {
                    (left, vi(t)?)
                };
                (
                    form,
                    O::VectorMemoryUpdate {
                        destination_mask,
                        vector,
                        base,
                    },
                )
            }
            (14, 0 | 2) => (
                if op == 60 { Vdiv } else { Vrsqrt },
                O::VectorFieldPair {
                    left,
                    left_lane: lane(mask % 4),
                    right,
                    right_lane: lane(mask / 4),
                },
            ),
            (14, 1) if s == 0 && mask % 4 == 0 => (
                Vsqrt,
                O::VectorFieldSource {
                    source: right,
                    lane: lane(mask / 4),
                },
            ),
            (14, 3) if mask | t | s == 0 => (Vwaitq, O::None),
            (15, 0) if mask < 4 => (
                Vmtir,
                O::VectorFloatingToInteger {
                    destination: vi(t)?,
                    source: left,
                    lane: lane(mask),
                },
            ),
            (15, 1) => (
                Vmfir,
                O::VectorIntegerToFloating {
                    destination_mask,
                    destination: right,
                    source: vi(s)?,
                },
            ),
            (15, 2) => {
                let lane = match mask {
                    8 => X,
                    4 => Y,
                    2 => Z,
                    1 => W,
                    _ => return None,
                };
                (
                    Vilwr,
                    O::VectorIntegerLoad {
                        lane,
                        destination: vi(t)?,
                        base: vi(s)?,
                    },
                )
            }
            (15, 3) => (
                Viswr,
                O::VectorIntegerStore {
                    destination_mask,
                    source: vi(t)?,
                    base: vi(s)?,
                },
            ),
            (16, 0 | 1) if s == 0 => (
                if op == 60 { Vrnext } else { Vrget },
                O::VectorRandomDestination {
                    destination_mask,
                    destination: right,
                },
            ),
            (16, 2 | 3) if t == 0 && mask < 4 => (
                if op == 62 { Vrinit } else { Vrxor },
                O::VectorFieldSource {
                    source: left,
                    lane: lane(mask),
                },
            ),
            _ => return None,
        },
        _ => return None,
    })
}

#[test]
pub(crate) fn entire_vu_macro_space() {
    let mut transfers = 0;
    primary(18, true, |word, rs, t, low| {
        let bytes = word.to_le_bytes();
        let pair = if rs < 16 {
            transfer(rs, t, low)
        } else {
            let s = u32::from(low >> 11);
            let d = u32::from((low >> 6) % 32);
            expected(rs - 16, t, s, d, word % 64)
        };
        if let Some((form, operands)) = pair {
            transfers += u32::from(rs < 16);
            let i = v::Instruction::new(form, operands).unwrap();
            check::<R5900>(PC, &bytes, i);
        } else {
            let result = R5900::decode_one(&bytes, &PC);
            assert!(result.is_err(), "{word:08x}: {result:?}");
        }
    });
    assert_eq!(transfers, 4 * 65536 + (32 + 32 + 26 + 24) * 32 * 2);
}
