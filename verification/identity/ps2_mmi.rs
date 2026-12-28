//! EE Core Instruction Set Manual 6.0, chapter 3. Exercise every
//! instruction diagram with different values in rs, rt and rd.
//! Use §7.2.1 for MTLO1 (row 010, column 011). The diagram on
//! p. 150 repeats MTHI1's function 010001 from p. 149.
use super::ps2::ee;
use r5900::{GeneralRegister, InstructionForm::*, Operands as O, ShiftAmount};

#[test]
fn multimedia_operands() {
    let (rs, rt, rd) = (5 << 21, 19 << 16, 11 << 11);
    let (s, t, d) = (
        GeneralRegister::new(5).unwrap(),
        GeneralRegister::new(19).unwrap(),
        GeneralRegister::new(11).unwrap(),
    );

    for (base, form) in [
        (0x7000_0008, Paddw),
        (0x7000_0009, Pmaddw),
        (0x7000_0029, Pmadduw),
        (0x7000_0048, Psubw),
        (0x7000_0088, Pcgtw),
        (0x7000_00a8, Pceqw),
        (0x7000_00c8, Pmaxw),
        (0x7000_00e8, Pminw),
        (0x7000_0108, Paddh),
        (0x7000_0109, Pmsubw),
        (0x7000_0128, Padsbh),
        (0x7000_0148, Psubh),
        (0x7000_0188, Pcgth),
        (0x7000_01a8, Pceqh),
        (0x7000_01c8, Pmaxh),
        (0x7000_01e8, Pminh),
        (0x7000_0208, Paddb),
        (0x7000_0248, Psubb),
        (0x7000_0288, Pcgtb),
        (0x7000_0289, Pinth),
        (0x7000_02a8, Pceqb),
        (0x7000_02a9, Pinteh),
        (0x7000_0309, Pmultw),
        (0x7000_0329, Pmultuw),
        (0x7000_0389, Pcpyld),
        (0x7000_03a9, Pcpyud),
        (0x7000_0408, Paddsw),
        (0x7000_0409, Pmaddh),
        (0x7000_0428, Padduw),
        (0x7000_0448, Psubsw),
        (0x7000_0449, Phmadh),
        (0x7000_0468, Psubuw),
        (0x7000_0488, Pextlw),
        (0x7000_0489, Pand),
        (0x7000_04a8, Pextuw),
        (0x7000_04a9, Por),
        (0x7000_04c8, Ppacw),
        (0x7000_04c9, Pxor),
        (0x7000_04e9, Pnor),
        (0x7000_0508, Paddsh),
        (0x7000_0509, Pmsubh),
        (0x7000_0528, Padduh),
        (0x7000_0548, Psubsh),
        (0x7000_0549, Phmsbh),
        (0x7000_0568, Psubuh),
        (0x7000_0588, Pextlh),
        (0x7000_05a8, Pextuh),
        (0x7000_05c8, Ppach),
        (0x7000_0608, Paddsb),
        (0x7000_0628, Paddub),
        (0x7000_0648, Psubsb),
        (0x7000_0668, Psubub),
        (0x7000_0688, Pextlb),
        (0x7000_06a8, Pextub),
        (0x7000_06c8, Ppacb),
        (0x7000_06e8, Qfsrv),
        (0x7000_0709, Pmulth),
    ] {
        ee(
            base | rs | rt | rd,
            form,
            O::ThreeGeneral {
                destination: d,
                left: s,
                right: t,
            },
        );
    }
    for (base, form) in [
        (0x7000_0068, Pabsw),
        (0x7000_0168, Pabsh),
        (0x7000_0689, Pexeh),
        (0x7000_06a9, Pexch),
        (0x7000_06c9, Prevh),
        (0x7000_06e9, Pcpyh),
        (0x7000_0788, Pext5),
        (0x7000_0789, Pexew),
        (0x7000_07a9, Pexcw),
        (0x7000_07c8, Ppac5),
        (0x7000_07c9, Prot3w),
    ] {
        ee(
            base | rt | rd,
            form,
            O::TwoGeneral {
                destination: d,
                source: t,
            },
        );
    }
    ee(
        0x7000_0004 | rs | rd,
        Plzcw,
        O::TwoGeneral {
            destination: d,
            source: s,
        },
    );
    for (base, form) in [
        (0x7000_0089, Psllvw),
        (0x7000_00c9, Psrlvw),
        (0x7000_00e9, Psravw),
    ] {
        ee(
            base | rs | rt | rd,
            form,
            O::ShiftVariable {
                destination: d,
                source: t,
                amount: s,
            },
        );
    }
    for (base, form) in [
        (0x7000_0034, Psllh),
        (0x7000_0036, Psrlh),
        (0x7000_0037, Psrah),
        (0x7000_003c, Psllw),
        (0x7000_003e, Psrlw),
        (0x7000_003f, Psraw),
    ] {
        ee(
            base | rt | rd | 13 << 6,
            form,
            O::ShiftImmediate {
                destination: d,
                source: t,
                amount: ShiftAmount::new(13).unwrap(),
            },
        );
    }
    for (base, form) in [
        (0x7000_001a, Div1),
        (0x7000_001b, Divu1),
        (0x7000_0349, Pdivw),
        (0x7000_0369, Pdivuw),
        (0x7000_0749, Pdivbw),
    ] {
        ee(base | rs | rt, form, O::GeneralPair { left: s, right: t });
    }
    for (base, form) in [
        (0x0000_0028, Mfsa),
        (0x7000_0010, Mfhi1),
        (0x7000_0012, Mflo1),
        (0x7000_0030, PmfhlLw),
        (0x7000_0070, PmfhlUw),
        (0x7000_00b0, PmfhlSlw),
        (0x7000_00f0, PmfhlLh),
        (0x7000_0130, PmfhlSh),
        (0x7000_0209, Pmfhi),
        (0x7000_0249, Pmflo),
    ] {
        ee(base | rd, form, O::GeneralDestination { destination: d });
    }
    for (base, form) in [
        (0x0000_0029, Mtsa),
        (0x7000_0011, Mthi1),
        (0x7000_0013, Mtlo1),
        (0x7000_0031, PmthlLw),
        (0x7000_0229, Pmthi),
        (0x7000_0269, Pmtlo),
    ] {
        ee(base | rs, form, O::GeneralSource { source: s });
    }
    for (base, form) in [(0x7800_0000, Lq), (0x7c00_0000, Sq)] {
        ee(
            base | rs | rt | 0xffd0,
            form,
            O::MemoryGeneral {
                register: t,
                base: s,
                offset: -48,
            },
        );
    }
    for (base, form) in [(0x0418_0000, Mtsab), (0x0419_0000, Mtsah)] {
        ee(
            base | rs | 5,
            form,
            O::SourceImmediate {
                source: s,
                immediate: 5,
            },
        );
    }
    for (base, form) in [
        (0x0000_0018, Mult),
        (0x0000_0019, Multu),
        (0x7000_0000, Madd),
        (0x7000_0001, Maddu),
        (0x7000_0018, Mult1),
        (0x7000_0019, Multu1),
        (0x7000_0020, Madd1),
        (0x7000_0021, Maddu1),
    ] {
        ee(
            base | rs | rt | rd,
            form,
            O::Multiply {
                destination: Some(d),
                left: s,
                right: t,
            },
        );
        ee(
            base | rs | rt,
            form,
            O::Multiply {
                destination: None,
                left: s,
                right: t,
            },
        );
    }
}
