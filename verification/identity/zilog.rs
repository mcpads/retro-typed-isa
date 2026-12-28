//! Zilog Z80 CPU User Manual UM0080, instruction group summaries and
//! per-instruction opcode diagrams. Documented forms only.
use super::check;
use z80::{
    AluOperation::{self, *},
    ByteOperand::{self, *},
    Condition as Cond,
    IndexRegister::*,
    Instruction::{self, *},
    InterruptMode::*,
    Register16::*,
    RotateShiftOperation::{self, *},
    StackRegister as Stack, Z80,
};

const BYTE: [ByteOperand; 8] = [B, C, D, E, H, L, IndirectHl, A];
const ALU: [AluOperation; 8] = [Add, Adc, Sub, Sbc, And, Xor, Or, Cp];
const ROT: [(u8, RotateShiftOperation); 7] = [
    (0, Rlc),
    (1, Rrc),
    (2, Rl),
    (3, Rr),
    (4, Sla),
    (5, Sra),
    (7, Srl),
];
fn z(bytes: &[u8], insn: Instruction) {
    check::<Z80>(0x4000, bytes, insn);
}

#[test]
fn primary_and_cb() {
    let one = |op, insn| z(&[op], insn);
    let abs = |op, insn| z(&[op, 0x35, 0x82], insn);
    for (x, r) in (0..).zip(BYTE) {
        one(0x04 | x << 3, IncR(r));
        one(0x05 | x << 3, DecR(r));
        z(&[0x06 | x << 3, 0xb2], LdRImm(r, 0xb2));
        for (y, src) in (0..).zip(BYTE) {
            if (x, y) != (6, 6) {
                one(0x40 | x << 3 | y, LdRR(r, src));
            }
        }
        for (y, op) in (0..).zip(ALU) {
            one(0x80 | y << 3 | x, AluR(op, r));
        }
        for (y, op) in ROT {
            z(&[0xcb, y << 3 | x], Rot(op, r));
        }
        for bit in 0..8 {
            let fields = bit << 3 | x;
            z(&[0xcb, 0x40 | fields], Bit(bit, r));
            z(&[0xcb, 0x80 | fields], Res(bit, r));
            z(&[0xcb, 0xc0 | fields], Set(bit, r));
        }
    }
    for (x, op) in (0..).zip(ALU) {
        z(&[0xc6 | x << 3, 0x91], AluImm(op, 0x91));
    }
    for (x, r) in (0..).zip([Bc, De, Hl, Sp]) {
        abs(0x01 | x << 4, LdRRImm(r, 0x8235));
        one(0x03 | x << 4, IncRR(r));
        one(0x09 | x << 4, AddHLRR(r));
        one(0x0b | x << 4, DecRR(r));
    }
    for (x, r) in (0..).zip([Stack::Bc, Stack::De, Stack::Hl, Stack::Af]) {
        one(0xc1 | x << 4, Pop(r));
        one(0xc5 | x << 4, Push(r));
    }
    let flags = [
        Cond::Nz,
        Cond::Z,
        Cond::Nc,
        Cond::C,
        Cond::Po,
        Cond::Pe,
        Cond::P,
        Cond::M,
    ];
    for (x, cc) in (0..).zip(flags) {
        if x < 4 {
            z(&[0x20 | x << 3, 0xbf], JrCond(cc, -65));
        }
        one(0xc0 | x << 3, RetCond(cc));
        abs(0xc2 | x << 3, JpCond(cc, 0x8235));
        abs(0xc4 | x << 3, CallCond(cc, 0x8235));
        one(0xc7 | x << 3, Rst(x * 8));
    }
    for (op, insn) in [
        (0, Nop),
        (0x02, LdBCA),
        (0x07, Rlca),
        (0x08, ExAFAF),
        (0x0a, LdABC),
        (0x0f, Rrca),
        (0x12, LdDEA),
        (0x17, Rla),
        (0x1a, LdADE),
        (0x1f, Rra),
        (0x27, Daa),
        (0x2f, Cpl),
        (0x37, Scf),
        (0x3f, Ccf),
        (0x76, Halt),
        (0xc9, Ret),
        (0xd9, Exx),
        (0xe3, ExSPHL),
        (0xe9, JpHL),
        (0xeb, ExDEHL),
        (0xf3, Di),
        (0xf9, LdSPHL),
        (0xfb, Ei),
    ] {
        one(op, insn);
    }
    z(&[0x10, 0xbf], Djnz(-65));
    z(&[0x18, 0xbf], Jr(-65));
    z(&[0xd3, 0x54], OutPortA(0x54));
    z(&[0xdb, 0x54], InAPort(0x54));
    abs(0x22, LdAddrHL(0x8235));
    abs(0x2a, LdHLAddr(0x8235));
    abs(0x32, LdAddrA(0x8235));
    abs(0x3a, LdAAddr(0x8235));
    abs(0xc3, Jp(0x8235));
    abs(0xcd, Call(0x8235));
}

#[test]
fn ed_transfers_and_blocks() {
    for (x, r) in (0..).zip(BYTE) {
        if r != IndirectHl {
            z(&[0xed, 0x40 | x << 3], InRC(r));
            z(&[0xed, 0x41 | x << 3], OutCR(r));
        }
    }
    for (x, r) in (0..).zip([Bc, De, Hl, Sp]) {
        z(&[0xed, 0x42 | x << 4], SbcHLRR(r));
        z(&[0xed, 0x4a | x << 4], AdcHLRR(r));
        z(&[0xed, 0x43 | x << 4, 0x35, 0x82], LdAddrRR(0x8235, r));
        z(&[0xed, 0x4b | x << 4, 0x35, 0x82], LdRRAddr(r, 0x8235));
    }
    for (op, insn) in [
        (0x44, Neg),
        (0x45, Retn),
        (0x4d, Reti),
        (0x46, Im(Im0)),
        (0x56, Im(Im1)),
        (0x5e, Im(Im2)),
        (0x47, LdIA),
        (0x4f, LdRA),
        (0x57, LdAI),
        (0x5f, LdAR),
        (0x67, Rrd),
        (0x6f, Rld),
        (0xa0, Ldi),
        (0xa1, Cpi),
        (0xa2, Ini),
        (0xa3, Outi),
        (0xa8, Ldd),
        (0xa9, Cpd),
        (0xaa, Ind),
        (0xab, Outd),
        (0xb0, Ldir),
        (0xb1, Cpir),
        (0xb2, Inir),
        (0xb3, Otir),
        (0xb8, Lddr),
        (0xb9, Cpdr),
        (0xba, Indr),
        (0xbb, Otdr),
    ] {
        z(&[0xed, op], insn);
    }
}

#[test]
fn ix_iy_and_displacement_before_cb_operation() {
    for (p, index) in [(0xdd, Ix), (0xfd, Iy)] {
        for (op, insn) in [
            (0x21, LdIxImm(index, 0x8235)),
            (0x22, LdAddrIx(0x8235, index)),
            (0x2a, LdIxAddr(index, 0x8235)),
        ] {
            z(&[p, op, 0x35, 0x82], insn);
        }
        for (op, insn) in [
            (0x23, IncIx(index)),
            (0x2b, DecIx(index)),
            (0xe1, PopIx(index)),
            (0xe3, ExSpIx(index)),
            (0xe5, PushIx(index)),
            (0xe9, JpIx(index)),
            (0xf9, LdSpIx(index)),
        ] {
            z(&[p, op], insn);
        }
        for (x, r) in (0..).zip([Bc, De, Hl, Sp]) {
            z(&[p, 0x09 | x << 4], AddIxRR(index, r));
        }
        for d in i8::MIN..=i8::MAX {
            let disp = d as u8;
            z(&[p, 0x34, disp], IncIxDisp(index, d));
            z(&[p, 0x35, disp], DecIxDisp(index, d));
            z(&[p, 0x36, disp, 0x31], LdIxDispImm(index, d, 0x31));
            for (x, r) in (0..).zip(BYTE) {
                if r != IndirectHl {
                    z(&[p, 0x46 | x << 3, disp], LdRIxDisp(r, index, d));
                    z(&[p, 0x70 | x, disp], LdIxDispR(index, d, r));
                }
            }
            for (x, op) in (0..).zip(ALU) {
                z(&[p, 0x86 | x << 3, disp], AluIxDisp(op, index, d));
            }
            for (x, op) in ROT {
                z(&[p, 0xcb, disp, x << 3 | 6], RotIxDisp(op, index, d));
            }
            for bit in 0..8 {
                z(&[p, 0xcb, disp, 0x46 | bit << 3], BitIxDisp(bit, index, d));
                z(&[p, 0xcb, disp, 0x86 | bit << 3], ResIxDisp(bit, index, d));
                z(&[p, 0xcb, disp, 0xc6 | bit << 3], SetIxDisp(bit, index, d));
            }
        }
    }
}
