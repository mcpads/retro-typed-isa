//! DDI 0100I A4 ADC, SBC and RSC, A5 addressing modes 1 and 2.
//! Concatenate C above Rm and divide by two. Compute signed and
//! unsigned results in a wider domain before narrowing the word.
use super::*;
use crate::alignment::{
    Error,
    arm::{Rule, scalar_address_with_carry},
};
use arm7tdmi::{
    AddressOffset, AddressOffsetLocation, AddressingMode2, Condition, DataOperation,
    ImmediateShift::RotateRightExtended, IndexMode, MemoryAddress, MemoryLocation, MemoryWidth,
    Operand2, ProcessorMode, TransferWidth,
};
use typed_isa_core::{AccessKind, AccessOccurrence};

const IRQ: AnalysisPoint = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);

fn rotated(nzcv: u8, rm: u32) -> u32 {
    let wide = u64::from(nzcv & 2 != 0) * (1 << 32) + u64::from(rm);
    (wide / 2) as u32
}

#[kani::proof]
fn alu_result_and_flags() {
    let nzcv = kani::any::<u8>() & 15;
    let [rn, rm]: [u32; 2] = kani::any();
    let set_flags: bool = kani::any();
    let r0 = Register::new(0).unwrap();
    let r2 = Register::new(2).unwrap();
    let op = kani::any::<u8>() % 3;
    let ins = ArmInstruction::DataProcessing {
        condition: Condition::Always,
        operation: match op {
            0 => DataOperation::AddWithCarry,
            1 => DataOperation::SubtractWithCarry,
            _ => DataOperation::ReverseSubtractWithCarry,
        },
        set_flags,
        first: r0,
        destination: r0,
        second: Operand2::Register {
            register: r2,
            shift: RotateRightExtended,
        },
    };
    let reg = |r| Location::Register(IRQ.register_location(r));
    let read = |l: &Location| {
        if *l == reg(r0) {
            Some(rn)
        } else if *l == reg(r2) {
            Some(rm)
        } else {
            None
        }
    };
    let word = written(Some(ins), &IRQ, &[], nzcv, &reg(r0), read);
    let flags = executed_flags(Some(ins), nzcv, |r| read(&reg(r)), |_| set_flags);

    let rhs = rotated(nzcv, rm);
    let c = i64::from(nzcv & 2 != 0);
    let exact = |x: i64, y: i64| match op {
        0 => x + y + c,
        1 => x - y - (1 - c),
        _ => y - x - (1 - c),
    };
    let unsigned = exact(i64::from(rn), i64::from(rhs));
    let signed = exact(i64::from(rn as i32), i64::from(rhs as i32));
    let narrowed = unsigned as u32;
    let carry = if op == 0 {
        unsigned >= 1 << 32
    } else {
        unsigned >= 0
    };
    let expected = 8 * u8::from(narrowed >= 1 << 31)
        + 4 * u8::from(narrowed == 0)
        + 2 * u8::from(carry)
        + u8::from(i32::try_from(signed).is_err());
    assert_eq!(word, Some(narrowed));
    assert_eq!(flags, 1 << if set_flags { expected } else { nzcv });
}

#[kani::proof]
#[kani::unwind(3)]
fn rrx_transfer_and_base() {
    let nzcv = kani::any::<u8>() & 15;
    let [base, rm]: [u32; 2] = kani::any();
    let post: bool = kani::any();
    let add: bool = kani::any();
    let r0 = Register::new(0).unwrap();
    let sp = IRQ.register_location(Register::SP);
    let source = IRQ.register_location(r0);
    let index = if post {
        IndexMode::PostIndexed
    } else {
        IndexMode::PreIndexed
    };
    let ins = ArmInstruction::SingleTransfer {
        condition: if nzcv & 2 != 0 {
            Condition::CarrySet
        } else {
            Condition::CarryClear
        },
        load: false,
        width: TransferWidth::Word,
        register: Register::new(2).unwrap(),
        address: AddressingMode2 {
            base: Register::SP,
            offset: AddressOffset::Register {
                register: r0,
                shift: RotateRightExtended,
            },
            add,
            index,
        },
    };
    assert!(Arm7TdmiArm::executes(&ins, nzcv));
    let address = MemoryAddress::ArmMode2 {
        base: sp,
        offset: AddressOffsetLocation::Register {
            register: source,
            shift: RotateRightExtended,
        },
        add,
        index,
    };
    let accesses = [LocationAccess {
        location: Location::Memory(MemoryLocation {
            address,
            width: MemoryWidth::Known(4),
        }),
        kind: AccessKind::Write,
        occurrence: AccessOccurrence::Conditional,
    }];
    let read = |l: &Location| {
        if *l == Location::Register(sp) {
            Some(base)
        } else if *l == Location::Register(source) {
            Some(rm)
        } else {
            flag(nzcv, l)
        }
    };
    let transfer = scalar_address_with_carry(
        address,
        Rule::Transfer(IRQ),
        |r| read(&Location::Register(r)),
        || read(&Location::Flag(Flag::Carry)).map(|c| c == 1),
    );
    let after = written(
        Some(ins),
        &IRQ,
        &accesses,
        nzcv,
        &Location::Register(sp),
        read,
    );
    let delta = i64::from(rotated(nzcv, rm));
    let full = i64::from(base) + if add { delta } else { -delta };
    let adjusted = u32::try_from(full).map_err(|_| Error::Overflow);
    assert_eq!(transfer, if post { Ok(base) } else { adjusted });
    assert_eq!(after, adjusted.ok());
}

mod arithmetic;
