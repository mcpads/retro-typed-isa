//! Preserve full far addresses, even if the low part alone hits the
//! overwritten byte range. No physical alias assumptions enter assembly.
use super::Rows;
use typed_isa_core::{DirectControlKind, LocalControlError, LocalControlFailure, TypedIsa};

fn refusal<C: std::fmt::Debug + Eq, S>(
    error: &LocalControlError<C, S>,
    target: C,
    linked: bool,
) -> bool {
    assert_eq!(error.site.target, target);
    assert_eq!(
        error.site.kind,
        if linked {
            DirectControlKind::LinkedTransfer
        } else {
            DirectControlKind::Transfer
        }
    );
    assert!(matches!(error.failure, LocalControlFailure::NotInstruction));
    false
}

fn far(width: u8, k: u8, other: bool, linked: bool) -> bool {
    let lo = 0x1000 + u16::from(k);
    let seg = 0x1000 + u16::from(other);
    let op = if linked { 0x9a } else { 0xea };
    let near = [op, k, 0x10, u8::from(other), 0x10];
    let wide = [op, k, 0x10, 0, 0, u8::from(other), 0x10];
    let wdc = [
        if linked { 0x22 } else { 0x5c },
        k,
        0x10,
        0x80 + u8::from(other),
    ];
    macro_rules! check {
        ($profile:ty, $code:expr, $nop:expr, $origin:expr, $target:expr,
         $builder:expr $(,$mode:expr)?; $failure:pat => $e:ident) => {{
            let origin=$origin;
            let decode=|bytes:&[u8]| <$profile>::decode_one(bytes,&origin).unwrap().into_instruction();
            let mut asm=$builder;
            asm.emit(decode(&$code)).emit(decode(&[$nop])).label("end");
            match asm.assemble(origin $(,$mode)?) {
                Ok(p)=>{
                    assert_eq!(p.bytes(),[&$code[..], &[$nop]].concat());
                    true
                }
                Err($failure)=>refusal(&$e,$target,linked),
                Err(e)=>panic!("unexpected far transfer error {e:?}"),
            }
        }};
    }
    let intel = i386::CodeLocation::new(0x1000, 0x1000);
    let dest = i386::CodeLocation::new(seg, u32::from(lo));
    match width {
        4 => check!(w65c816::W65C816M16X16, wdc, 0xea,
            w65c816::CodeLocation::new(0x80,0x1000), w65c816::CodeLocation::new(wdc[3],lo),
            w65c816::Assembler::new(), w65c816::CpuMode::NATIVE_M16_X16;
            w65c816::AssemblerError::LocalControl(e) => e),
        5 => {
            let pc = v30::CodeLocation {
                seg: 0x1000,
                off: 0x1000,
            };
            let target = v30::CodeLocation { seg, off: lo };
            let v = check!(v30::V30, near, 0x90, pc, target, v30::Assembler::new();
                v30::AssemblerError::LocalControl(e) => e);
            let mz = check!(v30mz::V30Mz, near, 0x90, pc, target, v30mz::Assembler::new();
                v30mz::AssemblerError::BaseAssembler(v30::AssemblerError::LocalControl(e)) => e);
            let i = check!(i386::I386Code16, near, 0x90, intel, dest, i386::Assembler::new(i386::CodeMode::Code16);
                i386::AssemblerError::LocalControl(e) => e);
            assert_eq!((mz, i), (v, v));
            v
        }
        7 => {
            check!(i386::I386Code32, wide, 0x90, intel, dest, i386::Assembler::new(i386::CodeMode::Code32);
            i386::AssemblerError::LocalControl(e) => e)
        }
        _ => unreachable!(),
    }
}

fn pool(k: u32) -> bool {
    use sh4::{Assembler, AssemblerError, Instruction, Register, Sh4Pr0Sz0, Sh4Profile};
    // BT disp8 / NOP / MOV.L @(disp,PC),R1. The pool is aligned to four.
    let word = 0x8900u16 | u16::from(((k as i32 - 4) / 2) as u8);
    let branch = Sh4Pr0Sz0::decode_one(&word.to_le_bytes(), &0x1000)
        .unwrap()
        .into_instruction();
    let mut asm = Assembler::new();
    asm.emit(branch)
        .emit(Instruction::Nop)
        .mov_l_literal(0x0009_0009, Register::R1)
        .emit_literal_pool()
        .emit(Instruction::Nop)
        .label("end");
    match asm.assemble(0x1000, Sh4Pr0Sz0::FPSCR) {
        Ok(p) => {
            assert_eq!(p.bytes().len(), 14);
            assert_eq!(
                p.instruction_spans()
                    .iter()
                    .map(|s| s.offset)
                    .collect::<Vec<_>>(),
                [0, 2, 4, 12]
            );
            true
        }
        Err(AssemblerError::LocalControl(e)) => refusal(&e, 0x1000 + k, false),
        Err(e) => panic!("pool target {k}: {e:?}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for width in [4, 5, 7] {
        for k in 0..=width + 2 {
            for other in [false, true] {
                let branch = far(width, k, other, false);
                assert_eq!(branch, far(width, k, other, true));
                rows.check(
                    "coordinate",
                    &[width.into(), k.into(), other.into()],
                    [branch.into()],
                );
            }
        }
    }
    for k in (0..=16).step_by(2) {
        rows.check("literal-pool", &[k], [pool(k).into()]);
    }
}
