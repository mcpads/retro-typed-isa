//! Compare the derived inventory to the existing architectural effects.
//! Each CPU crate checks its own opcode rules independently.
//! Unknown groups below come from MOS Appendix D, the NESdev unofficial
//! matrix and WDC Table 5-4. See the CPU crates for the selector gates.
use program_analysis::{RegisterAnalysis, alignment::Error, memory::MemoryProfile};
use typed_isa_core::{LocatedPoint, StaticSemantics};

fn inventory<S: MemoryProfile>(
    a: &RegisterAnalysis<S>,
    width: impl Fn(&S::Location) -> Option<u32>,
    expected_error: Option<Error>,
    op: u8,
) where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: std::hash::Hash,
{
    let expected = &a.graph().facts().instructions()[0]
        .semantics
        .location_accesses;
    let operands = a.memory_operands(0).unwrap();
    let mut remaining = operands.as_slice();
    let mut failures = 0;
    for source in expected {
        let Some(count) = width(&source.location) else {
            continue;
        };
        // Repeated stack accesses can be structurally identical. Each
        // must retain its own source, even at a wrap.
        let parts = remaining
            .iter()
            .take_while(|p| std::ptr::eq(source, p.source))
            .count();
        assert!(parts > 0, "lost access for {op:02x}");
        let mut seen = 0;
        for p in &remaining[..parts] {
            match p.bytes {
                Ok(span) => {
                    seen += span.last() - span.first() + 1;
                }
                Err(err) => {
                    assert_eq!(parts, 1);
                    assert_eq!(Some(err), expected_error, "unexpected failure for {op:02x}");
                    failures += 1;
                }
            }
        }
        if remaining[0].bytes.is_ok() {
            assert_eq!(seen, count, "wrong width for {op:02x}");
        }
        remaining = &remaining[parts..];
    }
    assert!(remaining.is_empty(), "extra operands for {op:02x}");
    assert_eq!(
        failures > 0,
        expected_error.is_some(),
        "disposition for {op:02x}"
    );
}

#[test]
fn every_rp2a03_selector_preserves_the_pointer_and_all_its_effects() {
    use rp2a03::{
        Location::{Memory, Register},
        MemoryAddress::{InterruptVector, Pointer},
        RegisterLocation::{StackPointer, X, Y},
        Rp2A03, decode_bytes,
    };
    let inputs = [
        (Register(X), 1),
        (Register(Y), 2),
        (Register(StackPointer), 0),
    ];
    for op in 0u8..=255 {
        let n = decode_bytes(&[op, 0xfe, 0x12]).unwrap();
        let a = RegisterAnalysis::<Rp2A03>::analyze_with_inputs(
            &[(0x8100, n)],
            0x8100,
            &inputs.map(|(l, _)| l),
            &inputs,
        )
        .unwrap();
        let error = match op {
            0x93 | 0x9b | 0x9c | 0x9e | 0x9f => Some(Error::Unsupported),
            n if matches!(n & 0x0f, 1 | 3) => Some(Error::Unresolved),
            _ => None,
        };
        inventory(
            &a,
            |l| match l {
                Memory(Pointer { .. } | InterruptVector) => Some(2),
                Memory(_) => Some(1),
                _ => None,
            },
            error,
            op,
        );
    }
}

#[test]
fn all_assigned_sm83_selectors_resolve_with_bound_registers() {
    use sm83::{
        ByteRegister::*,
        Location::{Memory, Register, StackPointer},
        Sm83, decode_bytes,
    };
    let regs = [
        Register(B),
        Register(C),
        Register(D),
        Register(E),
        Register(H),
        Register(L),
        StackPointer,
    ];
    let inputs = regs.map(|r| (r, 0x80));
    let mut legal = 0;
    for op in 0u8..=255 {
        let cb = [0xcb, op, 0];
        let normal = [op, 0, 0];
        let mut encodings = vec![cb];
        if !matches!(
            op,
            0xcb | 0xd3 | 0xdb | 0xdd | 0xe3 | 0xe4 | 0xeb | 0xec | 0xed | 0xf4 | 0xfc | 0xfd
        ) {
            encodings.push(normal);
        }
        for bytes in encodings {
            let ins = decode_bytes(&bytes).unwrap().into_instruction();
            let a = RegisterAnalysis::<Sm83>::analyze_with_inputs(
                &[(0x8100, ins)],
                0x8100,
                &regs,
                &inputs,
            )
            .unwrap();
            inventory(&a, |l| matches!(l, Memory(_)).then_some(1), None, op);
            legal += 1;
        }
    }
    assert_eq!(legal, 500);
}

#[test]
fn w65c816_exposes_unresolved_indirect_data_and_both_block_operands() {
    use w65c816::{
        AnalysisPoint, CodeLocation, CpuMode,
        Location::{self, Memory, Register},
        RegisterLocation::{DataBank, DirectPage, StackPointer, X, Y},
        *,
    };
    fn check<S>(mode: CpuMode)
    where
        S: MemoryProfile
            + StaticSemantics<
                AnalysisPoint = AnalysisPoint,
                Location = Location,
                CodeLocation = CodeLocation,
                Instruction = Instruction,
            >,
    {
        let pc = CodeLocation::new(0x88, 0x8100);
        let width = mode.widths().index;
        let inputs = [
            (Register(X(width)), 1),
            (Register(Y(width)), 2),
            (Register(DirectPage), 0x1200),
            (Register(DataBank), 0x70),
            (Register(StackPointer), 0x180),
        ];
        let regs = inputs.clone().map(|(l, _)| l);
        for op in 0u8..=255 {
            let n = decode_bytes(&[op, 0xff, 0x1e, 0x80], mode.widths())
                .unwrap()
                .instruction;
            let a = RegisterAnalysis::<S>::analyze_with_inputs(
                &[(pc, n)],
                AnalysisPoint::new(pc, mode),
                &regs,
                &inputs,
            )
            .unwrap();
            let error = match op {
                0x44 | 0x54 => Some(Error::Unsupported),
                n if matches!(n & 0x1f, 0x01 | 0x07 | 0x11 | 0x12 | 0x13 | 0x17) => {
                    Some(Error::Unresolved)
                }
                _ => None,
            };
            inventory(
                &a,
                |l| {
                    if let Memory(m) = l {
                        Some(m.byte_len().into())
                    } else {
                        None
                    }
                },
                error,
                op,
            );
        }
    }
    check::<W65C816M8X8>(CpuMode::Emulation);
    check::<W65C816M8X8>(CpuMode::NATIVE_M8_X8);
    check::<W65C816M8X16>(CpuMode::NATIVE_M8_X16);
    check::<W65C816M16X8>(CpuMode::NATIVE_M16_X8);
    check::<W65C816M16X16>(CpuMode::NATIVE_M16_X16);
}
