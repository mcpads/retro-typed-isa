//! Toshiba CPU900H §§3.2–3.3, addressing codes on p. 43, and the
//! instruction code maps in Appendix C. Raw bytes in manual order.
use super::{
    Rows,
    operand_policy::{Width, decode, memory, registers},
};
use program_analysis::{ByteSpan, RegisterAnalysis, alignment::Error};
use tlcs900h::{
    AnalysisPoint, CurrentBank, CurrentRegister, GeneralRegister, ImplicitState, Location,
    OperandSize, RegisterLocation, Tlcs900H,
};
use typed_isa_core::AccessKind;

const PC: u32 = 0x1000;
// CPU900H-18 describes a transfer-sized step. Here the zz field on
// CPU900H-43 encodes +1 for a four-byte transfer.
const AMBIGUOUS_UPDATE: &[u8] = &[0xe5, 0xf0, 0x26];

const MEMORY: &[&[u8]] = &[
    // Register indirect, signed d8 and signed d16.
    &[0x84, 0x21],
    &[0x94, 0x26],
    &[0xa4, 0x26],
    &[0xbc, 0xff, 0x66],
    &[0xac, 0x80, 0x26],
    &[0xe3, 0xf1, 0x00, 0x80, 0x26],
    &[0xf3, 0xf1, 0xff, 0x7f, 0x66],
    // XIX plus signed low byte, high byte or word of IY.
    &[0xe3, 0x03, 0xf0, 0xf4, 0x26],
    &[0xe3, 0x03, 0xf0, 0xf5, 0x26],
    &[0xe3, 0x07, 0xf0, 0xf4, 0x26],
    // Predecrement and postincrement by four, direct24 at FFFFFEh.
    &[0xe4, 0xf2, 0x26],
    &[0xe5, 0xf2, 0x26],
    &[0xe2, 0xfe, 0xff, 0xff, 0x26],
    &[0xf2, 0xfe, 0xff, 0xff, 0x66],
    // CPU900H-168. PUSH and POP of A, IZ and XIZ.
    &[0x14],
    &[0x15],
    &[0x2e],
    &[0x3e],
    &[0x4e],
    &[0x5e],
    // CALL and RET for false, zero and true. RETD 2. PUSH byte (XSP+).
    &[0xb4, 0xe0],
    &[0xb4, 0xe6],
    &[0xb4, 0xe8],
    &[0xb0, 0xf0],
    &[0xb0, 0xf6],
    &[0xb0, 0xf8],
    &[0x0f, 0x02, 0x00],
    &[0xc5, 0xfc, 0x04],
    AMBIGUOUS_UPDATE,
];
const REGISTER: &[&[u8]] = &[
    // LD XIZ, immediate. LDA XIZ with displacements and signed indices.
    &[0x46, 0xef, 0xbe, 0xad, 0xde],
    &[0xbc, 0x80, 0x36],
    &[0xf3, 0xf1, 0x00, 0x80, 0x36],
    &[0xf3, 0x03, 0xf0, 0xf5, 0x36],
    &[0xf3, 0x07, 0xf0, 0xf4, 0x36],
    // LDAR relative to PC+4. Loads and pops lose the destination value.
    &[0xf3, 0x13, 0x41, 0x13, 0x36],
    &[0xf3, 0x13, 0xfb, 0xff, 0x36],
    &[0xa4, 0x26],
    &[0xe4, 0xf2, 0x26],
    &[0xe5, 0xf2, 0x26],
    &[0x3e],
    &[0x4e],
    &[0x5e],
    // Negative LDAR crosses the 24-bit boundary. Do not assume the
    // upper bits of a long destination are cleared on this path.
    &[0xf3, 0x13, 0x00, 0x80, 0x36],
];

fn current(bank: CurrentBank, i: u8) -> Location {
    Location::Register(RegisterLocation::Current {
        bank,
        register: CurrentRegister::new(i).unwrap(),
        size: OperandSize::Long,
    })
}

fn cases(
    encodings: &[&[u8]],
    mut inspect: impl FnMut(&RegisterAnalysis<Tlcs900H>, &[u32], &[Location]),
) {
    // XIX, XIY, XIZ and XSP exist independently of the register file
    // pointer. Distinguish a known zero from a missing binding.
    let entry = AnalysisPoint::new(PC);
    let locations = [
        current(entry.current_bank, 4),
        current(entry.current_bank, 5),
        current(entry.current_bank, 6),
        Location::Implicit(ImplicitState::StackPointer),
    ];
    let iz = Some(0x1234_5678);
    let seeds = [
        [None, None, iz, None],
        [Some(0), Some(0x807f), iz, Some(0)],
        [Some(0xffff_fffe), Some(0x7f80), iz, Some(2)],
        [Some(0xabff_ffff), Some(0xffff), iz, Some(0x00ff_ffff)],
        [Some(0x1001), None, iz, Some(0x0100_0000)],
        [None, Some(0x8000), iz, Some(0xdead_beef)],
    ];
    for &raw in encodings {
        let code = [decode::<Tlcs900H>(PC, raw)];
        for (seed, values) in seeds.into_iter().enumerate() {
            let mut key = vec![raw.len() as u32];
            key.extend(raw.iter().copied().map(u32::from));
            key.extend([PC, seed as u32]);
            let mut inputs = Vec::new();
            for (location, value) in locations.into_iter().zip(values) {
                key.extend([u32::from(value.is_some()), value.unwrap_or(0)]);
                if let Some(n) = value {
                    inputs.push((location, n));
                }
            }
            let a = RegisterAnalysis::<Tlcs900H>::analyze_with_inputs(
                &code, entry, &locations, &inputs,
            )
            .unwrap();
            if raw == AMBIGUOUS_UPDATE {
                assert_eq!(a.values_after(0, &locations[0]), None);
            }
            inspect(&a, &key, &locations);
        }
    }
}

// CPU900H-10 gives the INCF transition from bank 3 to bank 0. XWA
// and XWA' now select different storage, while an absolute reference
// still sees its original bank. Only the low 24 bits reach the bus.
fn banks() {
    let entry = AnalysisPoint::with_current_bank(PC, 3);
    let bank3 = current(entry.current_bank, 0);
    let bank0 = Location::Register(RegisterLocation::Extended {
        register: GeneralRegister::new(0).unwrap(),
        size: OperandSize::Long,
    });
    let inputs = [(bank3, 0xab00_0300), (bank0, 0xcd00_0100)];
    let probes: &[(&[u8], u32)] = &[
        (&[0xa0, 0x26], 0x100),
        (&[0xe3, 0xe0, 0x26], 0x100),
        (&[0xe3, 0xd0, 0x26], 0x300),
        (&[0xe3, 0x30, 0x26], 0x300),
    ];
    for &(raw, expected) in probes {
        let code = [
            decode::<Tlcs900H>(PC, &[0x0c]),
            decode::<Tlcs900H>(PC + 1, raw),
        ];
        let a = RegisterAnalysis::<Tlcs900H>::analyze_with_inputs(
            &code,
            entry,
            &[bank3, bank0],
            &inputs,
        )
        .unwrap();
        let ops = a.memory_operands(1).unwrap();
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].source.kind, AccessKind::Read);
        assert_eq!(
            ops[0].bytes,
            Ok(ByteSpan::new(expected, 4).unwrap()),
            "{raw:x?}"
        );
    }
    // An explicit bank-0 fact alone must not resolve a current-bank load.
    let code = [decode::<Tlcs900H>(PC, &[0xa0, 0x26])];
    let a = RegisterAnalysis::<Tlcs900H>::analyze_with_inputs(
        &code,
        AnalysisPoint::new(PC),
        &[bank0],
        &inputs[1..],
    )
    .unwrap();
    assert_eq!(
        a.memory_operands(0).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
}

pub(super) fn compare(rows: &mut Rows) {
    cases(MEMORY, |a, key, _| {
        let expected = rows.expected("tlcs-memory", key);
        memory(a, 0, key, &expected, |loc| match loc {
            Location::Memory(m) => Some(Width::Fixed(m.byte_len)),
            _ => None,
        });
    });
    cases(REGISTER, |a, key, regs| {
        rows.check("tlcs-register", key, registers(a, 0, regs));
    });
    banks();
}
