//! Decode real memory instructions and retain the order of contiguous
//! parts. A wrapped or sparse transfer must not become one large interval.
use super::{Rows, span_fields};
use program_analysis::{RegisterAnalysis, memory::Operand};
use typed_isa_core::{AccessKind, AccessOccurrence};

fn fields<L>(ops: Vec<Operand<'_, L>>) -> Vec<u32> {
    let mut result = Vec::new();
    for op in ops {
        assert_eq!(op.source.occurrence, AccessOccurrence::Always);
        result.push(u32::from(op.source.kind == AccessKind::Write));
        result.extend(span_fields(op.bytes));
    }
    result
}

fn merge(base: u32, d: u32, op: u32) -> Vec<u32> {
    use allegrex::{Allegrex, AnalysisPoint, GeneralRegister, Location, VfpuPrefixState};
    let pc = 0x1000;
    let encoding = [
        0x8800_0000,
        0x9800_0000,
        0xa800_0000,
        0xb800_0000,
        0xf400_0000,
        0xf400_0002,
    ][op as usize];
    let word = encoding | 0x0081_0000 | d;
    let r = Location::GeneralRegister(GeneralRegister::A0);
    let a = RegisterAnalysis::<Allegrex>::analyze_with_inputs(
        &[(pc, allegrex::decode_word(word, pc).unwrap())],
        AnalysisPoint::new(pc, VfpuPrefixState::inactive()),
        &[r],
        &[(r, base)],
    )
    .unwrap();
    let out = fields(a.memory_operands(0).unwrap());
    if op < 4 {
        use psx_r3000a::{Location::Gpr, PsxR3000A, Register};
        let r = Gpr(Register::A0);
        let a = RegisterAnalysis::<PsxR3000A>::analyze_with_inputs(
            &[(pc, psx_r3000a::decode_word(word, pc).unwrap())],
            pc,
            &[r],
            &[(r, base)],
        )
        .unwrap();
        assert_eq!(fields(a.memory_operands(0).unwrap()), out);
    }
    out
}

fn m68(base: u32, op: u32) -> Vec<u32> {
    use m68000::{
        AddressRegister, AddressRegisterLocation as Bank, AnalysisPoint, CodeLocation, Location,
        Mc68000, PrivilegeMode,
    };
    let bytes: &[u8] = match op {
        0 => &[0x1f, 0x00],             // MOVE.B D0,-(A7)
        1 => &[0x10, 0x1f],             // MOVE.B (A7)+,D0
        2 => &[0x48, 0xe7, 0xc0, 0x80], // MOVEM.L D0-D1/A0,-(A7)
        3 => &[0x4c, 0xdf, 0x01, 0x03], // MOVEM.L (A7)+,D0-D1/A0
        4 => &[0x01, 0xc8, 0, 0],       // MOVEP.L D0,0(A0)
        _ => &[0x01, 0x48, 0, 0],       // MOVEP.L 0(A0),D0
    };
    let pc = CodeLocation::new(0x1000);
    let program = m68000::verify_placed_program(bytes, pc).unwrap();
    assert_eq!(program.len(), 1);
    let r = Location::AddressRegister(if op < 4 {
        Bank::SupervisorStackPointer
    } else {
        Bank::Register(AddressRegister::A0)
    });
    let a = RegisterAnalysis::<Mc68000>::analyze_with_inputs(
        &[(pc, program[0].instruction)],
        AnalysisPoint::new(pc, PrivilegeMode::Supervisor),
        &[r],
        &[(r, base)],
    )
    .unwrap();
    let mut out = vec![a.after(0, &r).unwrap().constant.unwrap()];
    out.extend(fields(a.memory_operands(0).unwrap()));
    out
}

fn wdc(start: u32, op: u32) -> Vec<u32> {
    use w65c816::{
        AnalysisPoint, CodeLocation, CpuMode, Location::Register, RegisterLocation as R,
        W65C816M8X8, W65C816M16X16,
    };
    let mode = if op == 0 {
        CpuMode::Emulation
    } else {
        CpuMode::NATIVE_M16_X16
    };
    let pc = CodeLocation::new(0x91, 0x8100);
    let bytes = match op {
        0 | 1 => [0xb5, 0xff, 0],                     // LDA $ff,X
        2 => [0xbd, start as u8, (start >> 8) as u8], // LDA abs,X
        3 => [0x48, 0, 0],
        _ => [0x68, 0, 0],
    };
    let ins = w65c816::decode_bytes(&bytes, mode.widths())
        .unwrap()
        .instruction;
    let input = [
        (Register(R::DirectPage), start),
        (Register(R::DataBank), 0xff),
        (Register(R::X(mode.widths().index)), 1),
        (Register(R::StackPointer), start),
    ];
    let given = if op == 0 {
        &input[..3]
    } else {
        input.as_slice()
    };
    let regs = input.each_ref().map(|(r, _)| r.clone());
    macro_rules! compare {
        ($cpu:ty) => {{
            let a = RegisterAnalysis::<$cpu>::analyze_with_inputs(
                &[(pc, ins)],
                AnalysisPoint::new(pc, mode),
                &regs,
                given,
            )
            .unwrap();
            fields(a.memory_operands(0).unwrap())
        }};
    }
    if op == 0 {
        compare!(W65C816M8X8)
    } else {
        compare!(W65C816M16X16)
    }
}

fn rp(bytes: &[u8], n: u32) -> Vec<u32> {
    use rp2a03::{Location::Register, RegisterLocation as R, Rp2A03};
    let regs = [Register(R::X), Register(R::StackPointer)];
    let a = RegisterAnalysis::<Rp2A03>::analyze_with_inputs(
        &[(0x8000, rp2a03::decode_bytes(bytes).unwrap())],
        0x8000,
        &regs,
        &regs.map(|r| (r, n)),
    )
    .unwrap();
    fields(a.memory_operands(0).unwrap())
}

pub(super) fn compare(rows: &mut Rows) {
    for high in [0, 0x7fff_fff0, 0xffff_fff0] {
        for low in 0..16 {
            for d in [0, 1, 4, 0x7ffc, 0x7fff, 0x8000, 0xfffc, 0xffff] {
                for op in 0..6 {
                    if op < 4 || d % 4 == 0 {
                        rows.check("merge", &[high + low, d, op], merge(high + low, d, op));
                    }
                }
            }
        }
    }
    for base in [
        0, 1, 2, 3, 11, 12, 0x1234, 0xfffff4, 0xfffffa, 0xffffff, 0x1000000, 0x12fffffe,
        0xfffffff8, 0xfffffffe, 0xffffffff,
    ] {
        for op in 0..6 {
            rows.check("m68", &[base, op], m68(base, op));
        }
    }
    for sp in [
        0, 1, 2, 0xfe, 0xff, 0x100, 0x1ff, 0x200, 0x7fff, 0xff00, 0xfffe, 0xffff,
    ] {
        for push in 0..=1 {
            let bytes = [if push == 1 { 0xc5 } else { 0xc1 }]; // PUSH/POP BC
            macro_rules! stack {
                ($cpu:ty, $decode:path, $reg:path) => {{
                    let ins = $decode(&bytes).unwrap();
                    let a = RegisterAnalysis::<$cpu>::analyze_with_inputs(
                        &[(0x4000, *ins.instruction())],
                        0x4000,
                        &[$reg],
                        &[($reg, sp)],
                    )
                    .unwrap();
                    let mut out = vec![a.after(0, &$reg).unwrap().constant.unwrap()];
                    out.extend(fields(a.memory_operands(0).unwrap()));
                    out
                }};
            }
            rows.check(
                "sm83",
                &[sp, push],
                stack!(sm83::Sm83, sm83::decode_bytes, sm83::Location::StackPointer),
            );
            rows.check(
                "z80",
                &[sp, push],
                stack!(z80::Z80, z80::decode_bytes, z80::Location::StackPointer),
            );
        }
        for op in 0..5 {
            rows.check("wdc", &[sp, op], wdc(sp, op));
        }
        rows.check("indirect", &[sp], rp(&[0x6c, sp as u8, (sp >> 8) as u8], 0));
    }
    for n in 0..256 {
        rows.check("zero-page", &[n], rp(&[0xb5, 0xff], n));
        for push in 0..=1 {
            rows.check(
                "page-one",
                &[n, push],
                rp(&[if push == 1 { 0x48 } else { 0x68 }], n),
            );
        }
    }
}
