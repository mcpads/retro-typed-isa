//! EE Core Instruction Set Manual 6.0, and VU User's Manual 6.0,
//! chapter 6. Instructions use distinct fd, fs, ft and nonzero masks.
use super::check;
use r5900::{
    GeneralRegister as G,
    InstructionForm::*,
    Operands as O, VectorDestinationMask as Mask, VectorFloatingRegister as F,
    VectorIntegerRegister as V,
    VectorLane::{self, *},
};

pub(super) fn ee(word: u32, form: r5900::InstructionForm, operands: r5900::Operands) {
    check::<r5900::R5900>(
        0x0010_0000,
        &word.to_le_bytes(),
        r5900::Instruction::new(form, operands).unwrap(),
    );
}

const LANES: [VectorLane; 4] = [X, Y, Z, W];

#[test]
fn vu_arithmetic_and_broadcast() {
    let (destination, left, right) = (F::new(7).unwrap(), F::new(11).unwrap(), F::new(23).unwrap());
    for bits in 0..16u32 {
        let destination_mask = Mask::new(bits as u8).unwrap();
        let fs = 0x4a00_0000 | bits << 21 | 11 << 11;
        let fs_fd = fs | 7 << 6;
        let ft_fs = fs | 23 << 16;
        let ft_fs_fd = ft_fs | 7 << 6;
        for (code, form) in [
            (0x28, Vadd),
            (0x29, Vmadd),
            (0x2a, Vmul),
            (0x2b, Vmax),
            (0x2c, Vsub),
            (0x2d, Vmsub),
            (0x2f, Vmini),
        ] {
            ee(
                ft_fs_fd | code,
                form,
                O::VectorThree {
                    destination_mask,
                    destination,
                    left,
                    right,
                },
            );
        }
        for (code, form) in [
            (0x1c, VmulQ),
            (0x1d, VmaxI),
            (0x1e, VmulI),
            (0x1f, VminiI),
            (0x20, VaddQ),
            (0x21, VmaddQ),
            (0x22, VaddI),
            (0x23, VmaddI),
            (0x24, VsubQ),
            (0x25, VmsubQ),
            (0x26, VsubI),
            (0x27, VmsubI),
        ] {
            ee(
                fs_fd | code,
                form,
                O::VectorTwo {
                    destination_mask,
                    destination,
                    source: left,
                },
            );
        }
        for (code, form) in [
            (0x2bc, Vadda),
            (0x2bd, Vmadda),
            (0x2be, Vmula),
            (0x2fc, Vsuba),
            (0x2fd, Vmsuba),
        ] {
            ee(
                ft_fs | code,
                form,
                O::VectorAccumulatorPair {
                    destination_mask,
                    left,
                    right,
                },
            );
        }
        for (code, form) in [
            (0x1fc, VmulaQ),
            (0x1fe, VmulaI),
            (0x23c, VaddaQ),
            (0x23d, VmaddaQ),
            (0x23e, VaddaI),
            (0x23f, VmaddaI),
            (0x27c, VsubaQ),
            (0x27d, VmsubaQ),
            (0x27e, VsubaI),
            (0x27f, VmsubaI),
        ] {
            ee(
                fs | code,
                form,
                O::VectorAccumulatorSource {
                    destination_mask,
                    source: left,
                },
            );
        }
        for (index, broadcast) in (0..).zip(LANES) {
            for (code, form) in [
                (0, VaddBc),
                (4, VsubBc),
                (8, VmaddBc),
                (0xc, VmsubBc),
                (0x10, VmaxBc),
                (0x14, VminiBc),
                (0x18, VmulBc),
            ] {
                ee(
                    ft_fs_fd | code | index,
                    form,
                    O::VectorBroadcast {
                        destination_mask,
                        destination,
                        left,
                        right,
                        broadcast,
                    },
                );
            }
            for (code, form) in [
                (0x3c, VaddaBc),
                (0x7c, VsubaBc),
                (0xbc, VmaddaBc),
                (0xfc, VmsubaBc),
                (0x1bc, VmulaBc),
            ] {
                ee(
                    ft_fs | code | index,
                    form,
                    O::VectorAccumulatorBroadcast {
                        destination_mask,
                        left,
                        right,
                        broadcast,
                    },
                );
            }
        }
        // Type 3 writes ft. The bits normally holding fd select the operation.
        for (code, form) in [
            (0x13c, Vitof0),
            (0x13d, Vitof4),
            (0x13e, Vitof12),
            (0x13f, Vitof15),
            (0x17c, Vftoi0),
            (0x17d, Vftoi4),
            (0x17e, Vftoi12),
            (0x17f, Vftoi15),
            (0x1fd, Vabs),
            (0x33c, Vmove),
            (0x33d, Vmr32),
        ] {
            ee(
                ft_fs | code,
                form,
                O::VectorTwo {
                    destination_mask,
                    destination: right,
                    source: left,
                },
            );
        }
    }
    let ft_fs = 0x4bc0_0000 | 23 << 16 | 11 << 11;
    ee(ft_fs | 0x1ff, Vclip, O::VectorPairXyz { left, right });
    ee(ft_fs | 0x2fe, Vopmula, O::VectorPairXyz { left, right });
    ee(
        ft_fs | 7 << 6 | 0x2e,
        Vopmsub,
        O::VectorThreeXyz {
            destination,
            left,
            right,
        },
    );
}

#[test]
fn vu_fields_and_memory_updates() {
    use r5900::VectorImmediate5;
    let (s, t) = (F::new(17).unwrap(), F::new(26).unwrap());
    let (is, it, id) = (V::new(3).unwrap(), V::new(6).unwrap(), V::new(11).unwrap());
    for (index, lane) in (0u32..).zip(LANES) {
        // dest has one bit per component, fsf and ftf are binary selectors.
        ee(
            0x4a00_03fe | (8 >> index) << 21 | 6 << 16 | 3 << 11,
            Vilwr,
            O::VectorIntegerLoad {
                lane,
                destination: it,
                base: is,
            },
        );
        ee(
            0x4a00_03fc | index << 21 | 6 << 16 | 17 << 11,
            Vmtir,
            O::VectorFloatingToInteger {
                destination: it,
                source: s,
                lane,
            },
        );
        ee(
            0x4a00_03bd | index << 23 | 26 << 16,
            Vsqrt,
            O::VectorFieldSource { source: t, lane },
        );
        for (code, form) in [(0x43e, Vrinit), (0x43f, Vrxor)] {
            ee(
                0x4a00_0000 | index << 21 | 17 << 11 | code,
                form,
                O::VectorFieldSource { source: s, lane },
            );
        }
        for (j, right_lane) in (0..).zip(LANES) {
            for (code, form) in [(0x3bc, Vdiv), (0x3be, Vrsqrt)] {
                let fields = 0x4a00_0000 | j << 23 | index << 21 | 26 << 16 | 17 << 11;
                ee(
                    fields | code,
                    form,
                    O::VectorFieldPair {
                        left: s,
                        left_lane: lane,
                        right: t,
                        right_lane,
                    },
                );
            }
        }
    }
    for bits in 0..16u32 {
        let destination_mask = Mask::new(bits as u8).unwrap();
        let co = 0x4a00_0000 | bits << 21;
        ee(
            co | 6 << 16 | 3 << 11 | 0x3ff,
            Viswr,
            O::VectorIntegerStore {
                destination_mask,
                source: it,
                base: is,
            },
        );
        ee(
            co | 26 << 16 | 3 << 11 | 0x3fd,
            Vmfir,
            O::VectorIntegerToFloating {
                destination_mask,
                destination: t,
                source: is,
            },
        );
        for (code, form) in [(0x37c, Vlqi), (0x37e, Vlqd)] {
            ee(
                co | 26 << 16 | 3 << 11 | code,
                form,
                O::VectorMemoryUpdate {
                    destination_mask,
                    vector: t,
                    base: is,
                },
            );
        }
        for (code, form) in [(0x37d, Vsqi), (0x37f, Vsqd)] {
            ee(
                co | 6 << 16 | 17 << 11 | code,
                form,
                O::VectorMemoryUpdate {
                    destination_mask,
                    vector: s,
                    base: it,
                },
            );
        }
        for (code, form) in [(0x43c, Vrnext), (0x43d, Vrget)] {
            ee(
                co | 26 << 16 | code,
                form,
                O::VectorRandomDestination {
                    destination_mask,
                    destination: t,
                },
            );
        }
    }
    for (code, form) in [(0x30, Viadd), (0x31, Visub), (0x34, Viand), (0x35, Vior)] {
        ee(
            0x4a00_0000 | 6 << 16 | 3 << 11 | 11 << 6 | code,
            form,
            O::VectorIntegerThree {
                destination: id,
                left: is,
                right: it,
            },
        );
    }
    for x in -16..=15i8 {
        ee(
            0x4a00_0032 | 6 << 16 | 3 << 11 | (x as u32 & 31) << 6,
            Viaddi,
            O::VectorIntegerImmediate {
                destination: it,
                source: is,
                immediate: VectorImmediate5::new(x).unwrap(),
            },
        );
    }
}

#[test]
fn vu_control_and_transfers() {
    use r5900::{VectorControlRegister, VectorInterlock::*, VectorMicroAddress};
    for (base, form) in [
        (0x4900_0000, Bc2f),
        (0x4901_0000, Bc2t),
        (0x4902_0000, Bc2fl),
        (0x4903_0000, Bc2tl),
    ] {
        ee(
            base | 0xfffc,
            form,
            O::Branch {
                target: 0x0010_0004 - 16,
            },
        );
    }
    let general = G::new(7).unwrap();
    let vector = F::new(19).unwrap();
    let control = VectorControlRegister::new(13).unwrap();
    for (bit, interlock) in [(0, Without), (1, With)] {
        for (base, form) in [(0x4840_0000, Cfc2), (0x48c0_0000, Ctc2)] {
            ee(
                base | 7 << 16 | 13 << 11 | bit,
                form,
                O::VectorControlTransfer {
                    general,
                    control,
                    interlock,
                },
            );
        }
        for (base, form) in [(0x4820_0000, Qmfc2), (0x48a0_0000, Qmtc2)] {
            ee(
                base | 7 << 16 | 19 << 11 | bit,
                form,
                O::VectorFloatingTransfer {
                    general,
                    vector,
                    interlock,
                },
            );
        }
    }
    for (code, form) in [(0xd800_0000, Lqc2), (0xf800_0000, Sqc2)] {
        ee(
            code | 7 << 21 | 19 << 16 | 0xffd0,
            form,
            O::VectorMemory {
                vector,
                base: general,
                offset: -48,
            },
        );
    }
    for n in [1, 0x1b26, 0x7fff] {
        ee(
            0x4a00_0038 | n << 6,
            Vcallms,
            O::VectorMicroCall {
                target: VectorMicroAddress::new(n * 8).unwrap(),
            },
        );
    }
    ee(0x4a00_d839, Vcallmsr, O::None);
    ee(0x4a00_02ff, Vnop, O::None);
    ee(0x4a00_03bf, Vwaitq, O::None);
}
