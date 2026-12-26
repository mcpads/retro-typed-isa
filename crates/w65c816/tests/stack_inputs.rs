//! WDC W65C816S (March 2024), §2.8, Table 2-1 and §§7.20–7.21.
//! E distinguishes two cases that have the same instruction lengths.
use typed_isa_core::AccessKind::{Read, Write};
use w65c816::{
    AccumulatorView::{Full, Low},
    CodeLocation, CpuMode, InstructionSemantics, Location,
    RegisterLocation::{Accumulator, StackPointer},
    StatusLocation::*,
    decode_bytes, semantics_at,
};

const MODES: [CpuMode; 5] = [
    CpuMode::Emulation,
    CpuMode::NATIVE_M8_X8,
    CpuMode::NATIVE_M8_X16,
    CpuMode::NATIVE_M16_X8,
    CpuMode::NATIVE_M16_X16,
];

fn facts(mode: CpuMode, op: u8) -> InstructionSemantics {
    let instruction = decode_bytes(&[op, 0x55], mode.widths())
        .unwrap()
        .instruction;
    semantics_at(&instruction, CodeLocation::new(0x82, 0x8000), mode).unwrap()
}

#[test]
fn only_native_tcs_can_copy_b_into_the_stack_high_byte() {
    for mode in MODES {
        let source = if mode == CpuMode::Emulation {
            Low
        } else {
            Full
        };
        for (op, src, dst) in [
            (0x1b, Accumulator(source), StackPointer),
            (0x3b, StackPointer, Accumulator(Full)),
        ] {
            let registers: Vec<_> = facts(mode, op)
                .location_accesses
                .into_iter()
                .filter_map(|a| match a.location {
                    Location::Register(r) => Some((r, a.kind)),
                    _ => None,
                })
                .collect();
            assert_eq!(registers, [(src, Read), (dst, Write)], "{mode:?} {op:02x}");
        }
    }
}

#[test]
fn emulation_stack_status_has_no_native_width_inputs_or_outputs() {
    for mode in MODES {
        // Bits 5 and 4 in the emulation frame are a constant and a break
        // indication. Neither is a saved/restored width selector.
        let mut flags = vec![Negative, Overflow, Decimal, InterruptDisable, Zero, Carry];
        if mode != CpuMode::Emulation {
            flags.extend([AccumulatorWidth, IndexWidth]);
        }
        for (op, kind) in [
            (0x08, Read),
            (0x00, Read),
            (0x02, Read),
            (0x28, Write),
            (0x40, Write),
        ] {
            let actual: Vec<_> = facts(mode, op)
                .location_accesses
                .into_iter()
                .filter_map(|a| match a.location {
                    Location::Status(flag) if a.kind == kind => Some(flag),
                    _ => None,
                })
                .collect();
            assert_eq!(actual.len(), flags.len(), "{mode:?} {op:02x} {actual:?}");
            assert!(
                flags.iter().all(|f| actual.contains(f)),
                "{mode:?} {op:02x} {actual:?}"
            );
        }
    }
}
