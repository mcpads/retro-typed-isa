//! Nintendo Game Boy Programming Manual, CPU instruction table, and
//! Pan Docs "CPU Instruction Set". CB 30..37 is SWAP on this CPU.
use super::check;
use sm83::{
    AluOperation::*, BitIndex::*, ByteOperand::*, Condition as Cond, IndirectAddress as Ind,
    Instruction::*, Register16 as Pair, RestartVector::*, RotateShiftOperation::*, Sm83,
    StackRegister as Stack,
};

#[test]
pub(crate) fn sm83_primary_and_cb() {
    let p = |bytes: &[u8], insn| check::<Sm83>(0x4000, bytes, insn);
    let one = |op, insn| p(&[op], insn);
    let abs = |op, insn| p(&[op, 0x35, 0x82], insn);
    let bytes = [B, C, D, E, H, L, IndirectHl, A];
    let alu = [Add, Adc, Sub, Sbc, And, Xor, Or, Cp];
    let shifts = [Rlc, Rrc, Rl, Rr, Sla, Sra, Swap, Srl];
    let bits = [B0, B1, B2, B3, B4, B5, B6, B7];
    for (x, r) in (0..).zip(bytes) {
        one(0x04 | x << 3, Increment8(r));
        one(0x05 | x << 3, Decrement8(r));
        p(&[0x06 | x << 3, 0xb2], Load8Immediate(r, 0xb2));
        for (y, src) in (0..).zip(bytes) {
            if (x, y) != (6, 6) {
                one(0x40 | x << 3 | y, Load8(r, src));
            }
        }
        for (y, op) in (0..).zip(alu) {
            one(0x80 | y << 3 | x, Alu8(op, r));
        }
        for (y, op) in (0..).zip(shifts) {
            p(&[0xcb, y << 3 | x], RotateShift(op, r));
        }
        for (y, bit) in (0..).zip(bits) {
            let fields = y << 3 | x;
            p(&[0xcb, 0x40 | fields], Bit(bit, r));
            p(&[0xcb, 0x80 | fields], ResetBit(bit, r));
            p(&[0xcb, 0xc0 | fields], SetBit(bit, r));
        }
    }
    for (x, op) in (0..).zip(alu) {
        p(&[0xc6 | x << 3, 0x91], AluImmediate(op, 0x91));
    }
    for (x, r) in (0..).zip([Pair::Bc, Pair::De, Pair::Hl, Pair::Sp]) {
        abs(0x01 | x << 4, Load16Immediate(r, 0x8235));
        one(0x03 | x << 4, Increment16(r));
        one(0x09 | x << 4, AddHl(r));
        one(0x0b | x << 4, Decrement16(r));
    }
    for (x, r) in (0..).zip([Ind::Bc, Ind::De, Ind::HlIncrement, Ind::HlDecrement]) {
        one(0x02 | x << 4, LoadIndirectFromA(r));
        one(0x0a | x << 4, LoadAFromIndirect(r));
    }
    for (x, r) in (0..).zip([Stack::Bc, Stack::De, Stack::Hl, Stack::Af]) {
        one(0xc1 | x << 4, Pop(r));
        one(0xc5 | x << 4, Push(r));
    }
    for (x, cc) in (0..).zip([Cond::Nz, Cond::Z, Cond::Nc, Cond::C]) {
        p(&[0x20 | x << 3, 0xbf], JumpRelativeIf(cc, -65));
        one(0xc0 | x << 3, ReturnIf(cc));
        abs(0xc2 | x << 3, JumpIf(cc, 0x8235));
        abs(0xc4 | x << 3, CallIf(cc, 0x8235));
    }
    for (x, vector) in (0..).zip([H00, H08, H10, H18, H20, H28, H30, H38]) {
        one(0xc7 | x << 3, Restart(vector));
    }
    for (op, insn) in [
        (0, Nop),
        (0x07, RotateLeftCircularA),
        (0x0f, RotateRightCircularA),
        (0x17, RotateLeftA),
        (0x1f, RotateRightA),
        (0x27, DecimalAdjustA),
        (0x2f, ComplementA),
        (0x37, SetCarryFlag),
        (0x3f, ComplementCarryFlag),
        (0x76, Halt),
        (0xc9, Return),
        (0xd9, ReturnFromInterrupt),
        (0xe2, LoadHighAddressCFromA),
        (0xe9, JumpHl),
        (0xf2, LoadAFromHighAddressC),
        (0xf3, DisableInterrupts),
        (0xf9, LoadSpFromHl),
        (0xfb, EnableInterrupts),
    ] {
        one(op, insn);
    }
    abs(0x08, LoadAddressFromSp(0x8235));
    abs(0xc3, Jump(0x8235));
    abs(0xcd, Call(0x8235));
    abs(0xea, LoadAddressFromA(0x8235));
    abs(0xfa, LoadAFromAddress(0x8235));
    p(&[0x10, 0], Stop);
    p(&[0x18, 0xbf], JumpRelative(-65));
    p(&[0xe0, 0xbf], LoadHighAddressFromA(0xbf));
    p(&[0xf0, 0xbf], LoadAFromHighAddress(0xbf));
    p(&[0xe8, 0xbf], AddSp(-65));
    p(&[0xf8, 0xbf], LoadHlFromSpPlus(-65));
}
