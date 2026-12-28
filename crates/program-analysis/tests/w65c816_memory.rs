//! WDC W65C816S §§3.5, 7.1–7.3 and Table 5-7. Test CPU addresses
//! before any cartridge mapping. Adjacent banks are intentionally distinct.
use program_analysis::{
    AnalysisError, RegisterAnalysis,
    alignment::Error::{self, Unresolved, Unsupported},
    memory::MemoryProfile,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    StaticSemantics,
};
use w65c816::{
    AnalysisPoint, CodeLocation, CpuMode,
    CpuMode::Emulation,
    Location::{self, Register},
    RegisterLocation::{self as Reg, DataBank as DB, DirectPage as DP, StackPointer as SP, X, Y},
    W65C816M8X8, W65C816M8X16, W65C816M16X8, W65C816M16X16,
    Width::{Eight, Sixteen},
    decode_bytes,
};

const NATIVE: CpuMode = CpuMode::NATIVE_M8_X8;
const WIDE: CpuMode = CpuMode::NATIVE_M16_X16;

type Transfer = (AccessKind, Result<(u32, u32), Error>);

fn transfers(mode: CpuMode, bytes: &[u8], given: &[(Reg, u32)]) -> Vec<Transfer> {
    fn run<S>(mode: CpuMode, bytes: &[u8], given: &[(Reg, u32)]) -> Vec<Transfer>
    where
        S: MemoryProfile
            + StaticSemantics<
                Location = Location,
                CodeLocation = CodeLocation,
                AnalysisPoint = AnalysisPoint,
                Instruction = w65c816::Instruction,
            >,
    {
        let mut ops = Vec::new();
        let mut pc = 0;
        while pc < bytes.len() {
            let decoded = decode_bytes(&bytes[pc..], mode.widths()).unwrap();
            ops.push((
                CodeLocation::new(0x91, 0x8100 + pc as u16),
                decoded.instruction,
            ));
            pc += decoded.len;
        }
        let mut locations: Vec<_> = [DP, DB, SP, X(mode.widths().index), Y(mode.widths().index)]
            .into_iter()
            .map(Register)
            .collect();
        locations.push(Register(Reg::Accumulator(w65c816::AccumulatorView::Full)));
        let inputs: Vec<_> = given.iter().map(|&(r, n)| (Register(r), n)).collect();
        let a = RegisterAnalysis::<S>::analyze_with_inputs(
            &ops,
            AnalysisPoint::new(ops[0].0, mode),
            &locations,
            &inputs,
        )
        .unwrap();
        (0..ops.len())
            .flat_map(|i| a.memory_operands(i).unwrap())
            .map(|op| (op.source.kind, op.bytes.map(|s| (s.first(), s.last()))))
            .collect()
    }
    match (mode.widths().accumulator, mode.widths().index) {
        (Eight, Eight) => run::<W65C816M8X8>(mode, bytes, given),
        (Eight, Sixteen) => run::<W65C816M8X16>(mode, bytes, given),
        (Sixteen, Eight) => run::<W65C816M16X8>(mode, bytes, given),
        (Sixteen, Sixteen) => run::<W65C816M16X16>(mode, bytes, given),
    }
}

#[test]
fn data_bank_carry_differs_from_indexed_control_within_the_program_bank() {
    let inputs = [(DB, 0x34), (X(Sixteen), 2)];
    assert_eq!(
        transfers(WIDE, &[0xbd, 0xfe, 0xff], &inputs),
        [(Read, Ok((0x350000, 0x350001)))]
    );
    assert_eq!(
        transfers(WIDE, &[0x8d, 0xff, 0xff], &inputs),
        [(Write, Ok((0x34ffff, 0x350000)))]
    );
    assert_eq!(
        transfers(WIDE, &[0x7c, 0xfe, 0xff], &inputs),
        [(Read, Ok((0x910000, 0x910001)))]
    );
    assert_eq!(
        transfers(WIDE, &[0x7c, 0xfd, 0xff], &inputs),
        [
            (Read, Ok((0x91ffff, 0x91ffff))),
            (Read, Ok((0x910000, 0x910000)))
        ]
    );
    assert_eq!(
        transfers(WIDE, &[0x6c, 0x34, 0x12], &inputs),
        [(Read, Ok((0x1234, 0x1235)))]
    );
    assert_eq!(
        transfers(WIDE, &[0x6c, 0xff, 0xff], &inputs),
        [(Read, Err(Unresolved))]
    );
    assert_eq!(
        transfers(WIDE, &[0xad, 0, 0], &[]),
        [(Read, Err(Unresolved))]
    );
}

#[test]
fn the_address_and_data_widths_are_independent() {
    let narrow = CpuMode::NATIVE_M8_X16;
    let wide = CpuMode::NATIVE_M16_X8;
    assert_eq!(
        transfers(narrow, &[0xa2, 1, 1, 0x9f, 0xff, 0xfe, 0xff], &[]),
        [(Write, Ok((0, 0)))]
    );
    assert_eq!(
        transfers(wide, &[0xa2, 1, 0x9f, 0xfe, 0xff, 0xff], &[]),
        [(Write, Ok((0xffffff, 0xffffff))), (Write, Ok((0, 0)))]
    );
    assert_eq!(
        transfers(narrow, &[0xbe, 0, 1], &[(DB, 2), (Y(Sixteen), 0x100)]),
        [(Read, Ok((0x20200, 0x20201)))]
    );
    assert_eq!(
        transfers(wide, &[0xa9, 0xff, 0xff, 0x5b, 0xa5, 0], &[]),
        [(Read, Ok((0xffff, 0xffff))), (Read, Ok((0, 0)))]
    );
}

#[test]
fn direct_page_wrap_depends_on_e_and_dl() {
    let code = [0xa2, 1, 0xb5, 0xff];
    for (mode, d, addr) in [
        (NATIVE, 0x2100, 0x2200),
        (Emulation, 0x2100, 0x2100),
        (Emulation, 0x2101, 0x2201),
        (NATIVE, 0xffff, 0xff),
    ] {
        assert_eq!(
            transfers(mode, &code, &[(DP, d)]),
            [(Read, Ok((addr, addr)))]
        );
    }
    let d = [(DP, 0x2100)];
    assert_eq!(
        transfers(Emulation, &[0xb2, 0xff], &d),
        [
            (Read, Ok((0x21ff, 0x21ff))),
            (Read, Ok((0x2100, 0x2100))),
            (Read, Err(Unresolved))
        ]
    );
    assert_eq!(
        transfers(Emulation, &[0xb7, 0xff], &d),
        [(Read, Ok((0x21ff, 0x2201))), (Read, Err(Unresolved))]
    );
    assert_eq!(
        transfers(Emulation, &[0xd4, 0xff], &[(DP, 0x2100), (SP, 0x100)]),
        [(Read, Ok((0x21ff, 0x2200))), (Write, Ok((0xff, 0x100)))]
    );
}

#[test]
fn stack_addressing_and_post_instruction_s_have_separate_wrapping_rules() {
    // Plain emulation pushes stay on page one. PEA can leave it during
    // the transfer, but the final stack pointer stays on page one.
    let s = [(SP, 0x100)];
    assert_eq!(
        transfers(Emulation, &[0x48, 0x48, 0x68], &s),
        [
            (Write, Ok((0x100, 0x100))),
            (Write, Ok((0x1ff, 0x1ff))),
            (Read, Ok((0x1ff, 0x1ff)))
        ]
    );
    assert_eq!(
        transfers(Emulation, &[0xf4, 0x34, 0x12, 0x83, 1], &s),
        [(Write, Ok((0xff, 0x100))), (Write, Ok((0x1ff, 0x1ff)))]
    );
    assert_eq!(
        transfers(Emulation, &[0x2b], &[(SP, 0x1ff)]),
        [(Read, Ok((0x200, 0x201)))]
    );
    assert_eq!(
        transfers(Emulation, &[0xb3, 1], &[(SP, 0x1ff)]),
        [(Read, Ok((0x200, 0x201))), (Read, Err(Unresolved))]
    );
    assert_eq!(
        transfers(WIDE, &[0x48, 0xa3, 1], &[(SP, 0)]),
        [
            (Write, Ok((0xffff, 0xffff))),
            (Write, Ok((0, 0))),
            (Read, Ok((0xffff, 0xffff))),
            (Read, Ok((0, 0)))
        ]
    );
}

#[test]
fn emulation_interrupts_and_native_interrupts_save_different_frames() {
    assert_eq!(
        transfers(Emulation, &[0x00, 0], &[(SP, 0x100)]),
        [
            (Write, Ok((0x1fe, 0x1ff))),
            (Write, Ok((0x100, 0x100))),
            (Read, Ok((0xfffe, 0xffff)))
        ]
    );
    assert_eq!(
        transfers(NATIVE, &[0x00, 0], &[(SP, 0x100)]),
        [(Write, Ok((0xfd, 0x100))), (Read, Ok((0xffe6, 0xffe7)))]
    );
}

#[test]
fn disputed_emulation_edges_and_unbounded_block_moves_are_explicit() {
    assert_eq!(
        transfers(Emulation, &[0xab], &[(SP, 0x1ff)]),
        [(Read, Err(Unsupported))]
    );
    assert_eq!(
        transfers(Emulation, &[0xa1, 0xf7], &[(DP, 0x11a), (X(Eight), 0xee)]),
        [(Read, Err(Unsupported)), (Read, Err(Unresolved))]
    );
    assert_eq!(
        transfers(NATIVE, &[0xa1, 0xf7], &[(DP, 0x11a), (X(Eight), 0xee)]),
        [(Read, Ok((0x2ff, 0x300))), (Read, Err(Unresolved))]
    );
    assert_eq!(
        transfers(WIDE, &[0x54, 0x80, 0x81], &[]),
        [(Read, Err(Unsupported)), (Write, Err(Unsupported))]
    );
}

#[test]
fn invalid_or_conflicting_entry_register_facts_fail_before_addressing() {
    let pc = CodeLocation::new(0x82, 0x8100);
    let code = [(
        pc,
        decode_bytes(&[0xea], Emulation.widths())
            .unwrap()
            .instruction,
    )];
    for (reg, value) in [
        (DB, 256),
        (SP, 0xff),
        (SP, 0x200),
        (DP, 0x10000),
        (X(Eight), 256),
        (X(Sixteen), 1),
        (Reg::ProgramBank, 0x82),
    ] {
        assert!(matches!(
            RegisterAnalysis::<W65C816M8X8>::analyze_with_inputs(
                &code,
                AnalysisPoint::new(pc, Emulation),
                &[Register(reg)],
                &[(Register(reg), value)]
            ),
            Err(AnalysisError::Input(0))
        ));
    }
}

#[test]
fn the_code_bank_is_part_of_image_identity_and_an_instruction_cannot_cross_it() {
    use program_analysis::{
        ByteSpan,
        memory::{Image, ImageError, ImagePart, Policy},
    };
    let store = decode_bytes(&[0x8f, 0x03, 0x80, 0x91], NATIVE.widths())
        .unwrap()
        .instruction; // STA $918003
    let policy = Policy {
        writable: &[ByteSpan::ALL],
        ..Policy::default()
    };
    let run = |bank, pc| {
        let at = CodeLocation::new(bank, pc);
        Image::<W65C816M8X8>::new(&[(at, store.clone())]).verify(
            AnalysisPoint::new(at, NATIVE),
            &[],
            &[],
            &policy,
        )
    };
    run(0x90, 0x8000).unwrap();
    let last = [(CodeLocation::new(0x90, 0xfffc), store.clone())];
    Image::<W65C816M8X8>::new(&last)
        .prepare()
        .unwrap()
        .check_output(&[0x8f, 0x03, 0x80, 0x91], |address| {
            Some(address.checked_sub(0x90fffc)? as usize)
        })
        .unwrap();
    assert!(matches!(
        run(0x91, 0x8000),
        Err(ImageError::Write {
            part: ImagePart::Instruction(0),
            address: 0x918003,
            ..
        })
    ));
    assert!(matches!(
        run(0x90, 0xfffd),
        Err(ImageError::Analysis(AnalysisError::Encoding(0)))
    ));
}

// W65C816S §3.5.6 and table 5-7. LDX does not set carry. Only the
// first alternative crosses the end of the CPU address space.
#[test]
fn one_index_choice_wraps_its_word_and_the_other_stays_contiguous() {
    use program_analysis::{
        ByteSpan,
        memory::{Policy, Reason, Violation},
    };
    let mode = CpuMode::NATIVE_M16_X8;
    // LDX #1 / BCC +2 / LDX #5 / STA $FFFFFE,X
    let ops: [(u16, &[u8]); 4] = [
        (0x8100, &[0xa2, 1]),
        (0x8102, &[0x90, 2]),
        (0x8104, &[0xa2, 5]),
        (0x8106, &[0x9f, 0xfe, 0xff, 0xff]),
    ];
    let ops = ops.map(|(pc, bs)| {
        (
            CodeLocation::new(0x91, pc),
            decode_bytes(bs, mode.widths()).unwrap().instruction,
        )
    });
    let a = RegisterAnalysis::<W65C816M16X8>::analyze(
        &ops,
        AnalysisPoint::new(ops[0].0, mode),
        &[Register(X(Eight))],
    )
    .unwrap();
    let i = (0..ops.len())
        .find(|&i| a.graph().input_index(i) == Some(3))
        .unwrap();
    let cases = a.memory_cases(i).unwrap();
    assert!(cases.strided().is_none());
    let spans = cases
        .alternatives()
        .iter()
        .map(|ops| {
            ops.iter()
                .map(|op| {
                    assert_eq!(op.source.kind, Write);
                    let b = op.bytes.unwrap();
                    (b.first(), b.last())
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(spans, [vec![(0xffffff, 0xffffff), (0, 0)], vec![(3, 4)]]);
    let writable = [(0xffffff, 1), (0, 1), (3, 2)].map(|(n, w)| ByteSpan::new(n, w).unwrap());
    for address in [0xfffffe, 0xffffff, 0, 1, 2, 3, 4, 5] {
        let result = a.verify_memory(&Policy {
            writable: &writable,
            protected: &[ByteSpan::new(address, 1).unwrap()],
            ..Policy::default()
        });
        let expected = match address {
            0xffffff | 0 | 3 | 4 => Err(Violation::Operand {
                input: 3,
                operand: usize::from(address == 0),
                kind: Write,
                reason: Reason::Protected { region: 0, address },
            }),
            _ => Ok(()),
        };
        assert_eq!(result, expected, "{address:#x}");
    }
}

// WDC §7.1 lists eight emulation-mode exceptions to the page-one
// limit. Model each stack cycle separately, then compare the exact
// set of bytes on the graph. PEI and JSR (a,X) also fetch a pointer.
#[test]
fn emulation_frames_at_every_s() {
    for (raw, n, wide) in [
        (&[0x48][..], 1i32, false),
        (&[0x68], -1, false),
        (&[0xda], 1, false),
        (&[0xfa], -1, false),
        (&[0x5a], 1, false),
        (&[0x7a], -1, false),
        (&[0x08], 1, false),
        (&[0x28], -1, false),
        (&[0x8b], 1, false),
        (&[0xab], -1, false),
        (&[0x4b], 1, false),
        (&[0x0b], 2, true),
        (&[0x2b], -2, true),
        (&[0xf4, 0x34, 0x12], 2, true),
        (&[0xd4, 0x34], 2, true),
        (&[0x62, 0, 0], 2, true),
        (&[0x20, 0x34, 0x12], 2, false),
        (&[0xfc, 0x34, 0x12], 2, true),
        (&[0x22, 0x34, 0x12, 0x80], 3, true),
        (&[0x60], -2, false),
        (&[0x6b], -3, true),
        (&[0, 0], 3, false),
        (&[2, 0], 3, false),
        (&[0x40], -3, false),
    ] {
        let kind = if n > 0 { Write } else { Read };
        for s in 0x100u32..0x200 {
            let parts = transfers(Emulation, raw, &[(SP, s), (DP, 0x2000), (X(Eight), 0)]);
            let bytes: Vec<_> = parts
                .into_iter()
                .filter_map(|(k, b)| (kind == k).then_some(b))
                .collect();
            if raw[0] == 0xab && s == 0x1ff {
                assert_eq!(bytes, [Err(Unsupported)]);
                continue;
            }
            let mut expected: Vec<_> = (0..n.unsigned_abs())
                .map(|i| {
                    let a = if n > 0 { s - i } else { s + 1 + i };
                    if wide { a } else { 0x100 + (a % 256) }
                })
                .collect();
            let mut actual: Vec<_> = bytes
                .into_iter()
                .flat_map(|b| {
                    let (lo, hi) = b.unwrap();
                    lo..=hi
                })
                .collect();
            expected.sort_unstable();
            actual.sort_unstable();
            assert_eq!(actual, expected, "{raw:02x?} S={s:04x}");
        }
    }
}
