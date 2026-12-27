//! Direct and linked transfers landing eight bytes after the opcode,
//! or in the first aligned operand unit. See the encodings in addresses.md
//! and variable.md. Data uses exactly the bytes of the ordinary filler.
use super::{
    Rows,
    layout::{Encoding, Layouts, Op, Tail},
};
use sh4::Sh4Profile;
use typed_isa_core::DirectControlKind::{LinkedTransfer, Transfer};

const fn op(target: &'static [u8], interior: &'static [u8]) -> Op {
    Op { target, interior }
}
const fn fixed(target: &'static [u8]) -> Op {
    op(target, &[])
}
const fn pair(filler: &'static [u8], branch: Op, call: Op) -> Encoding {
    Encoding {
        branch,
        call,
        filler,
    }
}

fn flat(k: usize) -> u32 {
    0x1000 + k as u32
}
fn short(k: usize) -> u16 {
    0x1000 + k as u16
}
fn segment(k: usize) -> v30::CodeLocation {
    v30::CodeLocation {
        seg: 0x1234,
        off: short(k),
    }
}

macro_rules! supplied {
    () => {
        false
    };
    ($method:expr) => {
        true
    };
}

// The profiles share builder operations but no assembler trait. Keep
// variant-specific calls here, leaving the assertions in layout.rs.
macro_rules! probe {
    ($ls:ident, $p:ty, $pc:expr, $enc:expr, $asm:ident = $new:expr $(, $mode:expr)?;
     $failure:pat => $err:ident $(; labels $jump:expr, $call:expr)? $(; with $data:ident)?) => {{
        let pc = $pc;
        let encoding = $enc;
        let cases = $ls.cases(&encoding, supplied!($($jump)?), supplied!($($data)?));
        for case in cases {
            let mut $asm = $new;
            let mut ops = case.instructions::<$p>(pc);
            let last = (case.tail == Tail::Code).then(|| ops.pop().unwrap());
            $(if case.symbolic {
                match case.kind {
                    Transfer => { $jump; }
                    LinkedTransfer => { $call; }
                }
            })?
            for op in ops {
                $asm.emit(op);
            }
            if case.named() {
                $asm.label("target").label("alias");
            }
            if let Some(op) = last {
                $asm.emit(op);
            }
            $(if case.tail == Tail::Data {
                $asm.$data(encoding.filler.to_vec());
            })?
            match $asm.assemble(pc(0) $(, $mode)?) {
                Ok(program) => case.success(pc, program.bytes(), program.instruction_spans(), program.resolved_labels()),
                Err($failure) => case.failure(pc, &$err),
                Err(error) => panic!("{}: {case:?}: {error:?}", stringify!($p)),
            }
        }
    }};
}

pub(super) fn compare(rows: &mut Rows) {
    let layouts = Layouts::read(rows);
    short_pc(&layouts);
    intel(&layouts);
    variable(&layouts);
    arm(&layouts);
    risc(&layouts);
}

fn short_pc(l: &Layouts) {
    let jr = pair(
        &[0],
        op(&[0x18, 6], &[0x18, 0xff]),
        op(&[0xcd, 8, 0x10], &[0xcd, 1, 0x10]),
    );
    probe!(l, sm83::Sm83, short, jr, a = sm83::Assembler::new();
        sm83::AssemblerError::LocalControl(e) => e;
        labels a.jump_relative("target"), a.call("target"); with data);
    probe!(l, z80::Z80, short, jr, a = z80::Assembler::new();
        z80::AssemblerError::LocalControl(e) => e;
        labels a.jr("target"), a.call("target"));
    let jsr = op(&[0x20, 8, 0x10], &[0x20, 1, 0x10]);
    let bra = pair(&[0xea], op(&[0x80, 6], &[0x80, 0xff]), jsr);
    let bne = pair(&[0xea], op(&[0xd0, 6], &[0xd0, 0xff]), jsr);
    probe!(l, huc6280::HuC6280, short, bra, a = huc6280::Assembler::new();
        huc6280::AssemblerError::LocalControl(e) => e;
        labels a.emit_label_ref(huc6280::Mnemonic::Bra, huc6280::AddressingMode::Relative, "target"),
               a.emit_label_ref(huc6280::Mnemonic::Jsr, huc6280::AddressingMode::Absolute, "target"); with data);
    probe!(l, rp2a03::Rp2A03, short, bne, a = rp2a03::Assembler::new();
        rp2a03::AssemblerError::LocalControl(e) => e;
        labels a.emit_label_ref(rp2a03::Mnemonic::Bne, rp2a03::AddressingMode::Relative, "target"),
               a.emit_label_ref(rp2a03::Mnemonic::Jsr, rp2a03::AddressingMode::Absolute, "target"); with data);
    let bank = |k| w65c816::CodeLocation::new(0x80, short(k));
    probe!(l, w65c816::W65C816M16X16, bank, bra, a = w65c816::Assembler::new(), w65c816::CpuMode::NATIVE_M16_X16;
        w65c816::AssemblerError::LocalControl(e) => e;
        labels a.emit_label_ref(w65c816::Mnemonic::Bra, w65c816::AddressingMode::Relative8, "target"),
               a.emit_label_ref(w65c816::Mnemonic::Jsr, w65c816::AddressingMode::Absolute, "target"); with data);
}

fn intel(l: &Layouts) {
    use i386::CodeMode;
    let jmp = op(&[0xeb, 6], &[0xeb, 0xff]);
    let small = pair(&[0x90], jmp, op(&[0xe8, 5, 0], &[0xe8, 0xfe, 0xff]));
    let wide = pair(
        &[0x90],
        jmp,
        op(&[0xe8, 3, 0, 0, 0], &[0xe8, 0xfc, 0xff, 0xff, 0xff]),
    );
    probe!(l, v30::V30, segment, small, a = v30::Assembler::new();
        v30::AssemblerError::LocalControl(e) => e;
        labels a.emit_jump_short("target"), a.emit_call_near("target"));
    probe!(l, v30mz::V30Mz, segment, small, a = v30mz::Assembler::new();
        v30mz::AssemblerError::BaseAssembler(v30::AssemblerError::LocalControl(e)) => e;
        labels a.emit_jump_short("target"), a.emit_call_near("target"));
    let cs = |k| i386::CodeLocation::new(8, flat(k));
    probe!(l, i386::I386Code16, cs, small, a = i386::Assembler::new(CodeMode::Code16);
        i386::AssemblerError::LocalControl(e) => e; with data);
    probe!(l, i386::I386Code32, cs, wide, a = i386::Assembler::new(CodeMode::Code32);
        i386::AssemblerError::LocalControl(e) => e; with data);
}

fn variable(l: &Layouts) {
    let tlcs = pair(
        &[0],
        op(&[0x68, 6], &[0x68, 0xff]),
        op(&[0x1e, 5, 0], &[0x1e, 0xfe, 0xff]),
    );
    probe!(l, tlcs900h::Tlcs900H, flat, tlcs, a = tlcs900h::Assembler::new();
        tlcs900h::AssemblerError::LocalControl(e) => e;
        labels a.jump_relative_to_label(tlcs900h::Condition::True,"target"), a.call_relative_to_label("target"); with data);
    let mc = pair(
        &[0x4e, 0x71],
        op(&[0x60, 0, 0, 6], &[0x60, 0, 0, 0]),
        op(&[0x61, 0, 0, 6], &[0x61, 0, 0, 0]),
    );
    probe!(l, m68000::Mc68000, |k| m68000::CodeLocation::new(flat(k)), mc, a = m68000::Assembler::new();
        m68000::AssemblerError::LocalControl(e) => e;
        labels a.bra("target"), a.bsr("target"));
    let nec = pair(
        &[0, 0],
        op(&[0, 0xa8, 8, 0], &[0, 0xa8, 2, 0]),
        op(&[0, 0xac, 8, 0], &[0, 0xac, 2, 0]),
    );
    probe!(l, v810::V810, flat, nec, a = v810::Assembler::new();
        v810::AssemblerError::LocalControl(e) => e;
        labels a.jump_relative("target"), a.jump_and_link("target"); with data);
}

fn arm(l: &Layouts) {
    use arm7tdmi::{self as v4, Condition::Always};
    use arm946e_s as v5;
    let thumb = pair(
        &[0xc0, 0x46],
        fixed(&[2, 0xe0]),
        op(&[0, 0xf0, 2, 0xf8], &[0xff, 0xf7, 0xff, 0xff]),
    );
    let arm = pair(
        &[0, 0, 0xa0, 0xe1],
        fixed(&[0, 0, 0, 0xea]),
        fixed(&[0, 0, 0, 0xeb]),
    );
    probe!(l, v4::Arm7TdmiThumb, flat, thumb, a = v4::ThumbAssembler::new();
        v4::ThumbAssemblerError::LocalControl(e) => e; labels a.jump_label("target"), a.call_label("target"); with data);
    probe!(l, v5::Arm946EsThumb, flat, thumb, a = v5::ThumbAssembler::new();
        v5::ThumbAssemblerError::LocalControl(e) => e; labels a.jump_label("target"), a.call_label("target"); with data);
    probe!(l, v4::Arm7TdmiArm, flat, arm, a = v4::ArmAssembler::new();
        v4::ArmAssemblerError::LocalControl(e) => e;
        labels a.branch_to_label(Always,"target"), a.call_label(Always,"target"); with data);
    probe!(l, v5::Arm946EsArm, flat, arm, a = v5::ArmAssembler::new();
        v5::ArmAssemblerError::LocalControl(e) => e;
        labels a.branch_to_label(Always,"target"), a.call_label(Always,"target"); with data);
}

fn risc(l: &Layouts) {
    use powerpc_gekko_750cl as ppc;
    use psx_r3000a as psx;
    use r5900::InstructionForm::{J, Jal};
    use vr4300::StatusFr;
    let sh2 = pair(&[0, 9], fixed(&[0xa0, 2]), fixed(&[0xb0, 2]));
    let sh4 = pair(&[9, 0], fixed(&[2, 0xa0]), fixed(&[2, 0xb0]));
    probe!(l, sh2::Sh2, flat, sh2, a = sh2::Assembler::new();
        sh2::AssemblerError::LocalControl(e) => e; labels a.bra("target"), a.bsr("target"));
    probe!(l, sh4::Sh4Pr0Sz0, flat, sh4, a = sh4::Assembler::new(), sh4::Sh4Pr0Sz0::FPSCR;
        sh4::AssemblerError::LocalControl(e) => e; labels a.bra("target"), a.bsr("target"));
    let power = pair(
        &[0x60, 0, 0, 0],
        fixed(&[0x48, 0, 0, 8]),
        fixed(&[0x48, 0, 0, 9]),
    );
    probe!(l, ppc::PowerPc750Cl, flat, power, a = ppc::Assembler::new();
        ppc::AssemblerError::LocalControl(e) => e;
        labels a.branch_to_label(false,"target"), a.branch_to_label(true,"target"); with data);
    probe!(l, ppc::PowerPcGekko, flat, power, a = ppc::GekkoAssembler::new();
        ppc::AssemblerError::LocalControl(e) => e;
        labels a.branch_to_label(false,"target"), a.branch_to_label(true,"target"); with data);
    let le = pair(&[0; 4], fixed(&[2, 4, 0, 8]), fixed(&[2, 4, 0, 12]));
    let be = pair(&[0; 4], fixed(&[8, 0, 4, 2]), fixed(&[12, 0, 4, 2]));
    probe!(l, psx::PsxR3000A, flat, le, a = psx::Assembler::new();
        psx::AssemblerError::LocalControl(e) => e; labels a.jump("target"), a.call("target"));
    probe!(l, allegrex::Allegrex, flat, le, a = allegrex::Assembler::new();
        allegrex::AssemblerError::LocalControl(e) => e;
        labels a.jump_to_label(false,"target"), a.jump_to_label(true,"target"); with data);
    probe!(l, r5900::R5900, flat, le, a = r5900::Assembler::new();
        r5900::AssemblerError::LocalControl(e) => e;
        labels a.jump_to_label(J,"target"), a.jump_to_label(Jal,"target"); with data);
    let pc64 = |k| u64::from(flat(k));
    probe!(l, vr4300::Vr4300Fr0, pc64, be, a = vr4300::Assembler::new(), StatusFr::Zero;
        vr4300::AssemblerError::LocalControl(e) => e;
        labels a.jump_to_label(false,"target"), a.jump_to_label(true,"target"); with data);
    probe!(l, vr4300::Vr4300Fr1, pc64, be, a = vr4300::Assembler::new(), StatusFr::One;
        vr4300::AssemblerError::LocalControl(e) => e;
        labels a.jump_to_label(false,"target"), a.jump_to_label(true,"target"); with data);
}
