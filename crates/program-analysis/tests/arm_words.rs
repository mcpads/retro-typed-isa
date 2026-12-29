//! ARM DDI 0100I A2.4, A4 LDM/STM, A5.4 and A7.1.27/.49/.50/.57.
//! Fixed instruction fields, physical banks and byte intervals. Neither
//! the encoder nor the reverse transfer defines any expected word.
use arm7tdmi::{
    AnalysisPoint as Point, Arm7TdmiArm, BlockAddressing::*, Condition, Location,
    ProcessorMode as Mode, Register as R, RegisterBank as Bank, RegisterLocation::*,
    decode_arm_bytes, decode_thumb_bytes,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::arm7::{self, BlockTransfer, BlockWord},
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
};

const PC: u32 = 0x0300_0000;
const IRQ: Point = Point::arm(PC, Mode::Irq);
const SP: u32 = 0x0300_7f00;
const IRQ_SP: arm7tdmi::RegisterLocation = Banked {
    register: R::SP,
    bank: Bank::Irq,
};
const IRQ_LR: arm7tdmi::RegisterLocation = Banked {
    register: R::LINK,
    bank: Bank::Irq,
};

fn low(n: u8) -> arm7tdmi::RegisterLocation {
    Unbanked(R::new(n).unwrap())
}

fn word(register: arm7tdmi::RegisterLocation, address: u32) -> BlockWord {
    BlockWord {
        register,
        bytes: Ok(ByteSpan::new(address, 4).unwrap()),
    }
}

fn arm(bits: u32, at: Point, base: arm7tdmi::RegisterLocation, value: u32) -> BlockTransfer {
    let op = decode_arm_bytes(&bits.to_le_bytes()).unwrap();
    let read = |r| (r == base).then_some(value);
    let block = arm7::arm_block(&op, at, read).unwrap().unwrap();
    assert_eq!(
        [block.operand.clone()],
        arm7::arm_operands(&op, at, read).unwrap().as_slice()
    );
    block
}

#[test]
fn same_extent_distinguishes_saved_link_and_general_register() {
    // STMDB sp!, {r4,lr} and STMDB sp!, {r4,r5}
    let link = arm(0xe92d_4010, IRQ, IRQ_SP, SP);
    let pair = arm(0xe92d_0030, IRQ, IRQ_SP, SP);
    assert_eq!(link.operand, pair.operand);
    assert_eq!(link.operand.source.kind, Write);
    assert_eq!(link.operand.source.occurrence, Always);
    assert_eq!(link.base, IRQ_SP);
    assert_eq!(link.addressing, DecrementBefore);
    assert_eq!(link.write_back, Some(Ok(0x0300_7ef8)));
    assert_eq!(
        link.words,
        [word(low(4), 0x0300_7ef8), word(IRQ_LR, 0x0300_7efc)]
    );
    assert_eq!(
        pair.words,
        [word(low(4), 0x0300_7ef8), word(low(5), 0x0300_7efc)]
    );

    // LDMNEIA sp!, {r4,pc}. On the taken path only.
    let pop = arm(0x18bd_8010, IRQ, IRQ_SP, 0x0300_7ef8);
    assert_eq!(pop.operand.source.kind, Read);
    assert_eq!(pop.operand.source.occurrence, Conditional);
    assert_eq!(pop.condition, Condition::NotEqual);
    assert_eq!(pop.write_back, Some(Ok(SP)));
    assert_eq!(
        pop.words,
        [word(low(4), 0x0300_7ef8), word(ProgramCounter, 0x0300_7efc)]
    );
    let op = decode_arm_bytes(&0x18bd_8010u32.to_le_bytes()).unwrap();
    let sp = Location::Register(IRQ_SP);
    let graph = RegisterAnalysis::<Arm7TdmiArm>::analyze_with_inputs(
        &[(PC, op)],
        IRQ,
        &[sp],
        &[(sp, 0x0300_7ef8)],
    )
    .unwrap();
    assert_eq!(graph.arm7_block(0), Some(pop));
    assert_eq!(graph.arm7_block(1), None);
    assert_eq!(graph.after(0, &sp).unwrap().constant, None);
}

#[test]
fn user_bank_and_exception_return_use_different_data_banks() {
    let at = Point::arm(PC, Mode::Fiq);
    let sp = Banked {
        register: R::SP,
        bank: Bank::Fiq,
    };
    let r8 = |bank| High {
        register: R::new(8).unwrap(),
        bank,
    };
    let lr = |bank| Banked {
        register: R::LINK,
        bank,
    };
    // STMDA sp,{r8,lr}^ and LDMIB sp,{r8,lr}^ use User data and FIQ base.
    for (bits, kind, lo) in [(0xe84d_4100, Write, 0xffc), (0xe9dd_4100, Read, 0x1004)] {
        let user = arm(bits, at, sp, 0x1000);
        assert_eq!(user.base, sp);
        assert_eq!(user.operand.source.kind, kind);
        assert_eq!(user.write_back, None);
        assert_eq!(
            user.words,
            [
                word(r8(Bank::UserSystem), lo),
                word(lr(Bank::UserSystem), lo + 4)
            ]
        );
    }
    // LDMIA sp!,{r8,lr,pc}^ uses current FIQ registers before restoring CPSR.
    let ret = arm(0xe8fd_c100, at, sp, 0x1000);
    assert_eq!(
        ret.words,
        [
            word(r8(Bank::Fiq), 0x1000),
            word(lr(Bank::Fiq), 0x1004),
            word(ProgramCounter, 0x1008)
        ]
    );
    assert_eq!(ret.write_back, Some(Ok(0x100c)));
    for mode in [Mode::User, Mode::System] {
        let user = decode_arm_bytes(&0xe84d_4100u32.to_le_bytes()).unwrap();
        assert_eq!(
            arm7::arm_block(&user, Point::arm(PC, mode), |_| Some(SP)),
            Err(Error::Instruction)
        );
    }
}

#[test]
fn thumb_special_register_and_base_load_override() {
    let at = Point::thumb(PC, Mode::Irq);
    let thumb = |bits: u16, base| {
        let op = decode_thumb_bytes(&bits.to_le_bytes()).unwrap();
        arm7::thumb_block(&op, at, |r| (r == base).then_some(0x80))
            .unwrap()
            .unwrap()
    };
    let push = thumb(0xb581, IRQ_SP);
    assert_eq!(
        push.words,
        [word(low(0), 0x74), word(low(7), 0x78), word(IRQ_LR, 0x7c)]
    );
    let pop = thumb(0xbd00, IRQ_SP);
    assert_eq!(pop.words, [word(ProgramCounter, 0x80)]);
    // STMIA r2!,{r2,r7} stores original r2 first.
    let store = thumb(0xc284, low(2));
    assert_eq!(store.words, [word(low(2), 0x80), word(low(7), 0x84)]);
    assert_eq!(store.write_back, Some(Ok(0x88)));
    // LDMIA r2!,{r1,r2}: second word replaces r2, no final address update.
    let load = thumb(0xca06, low(2));
    assert_eq!(load.words, [word(low(1), 0x80), word(low(2), 0x84)]);
    assert_eq!(load.write_back, None);
}

#[test]
fn failed_resolution_never_certifies_part_of_a_list() {
    let op = decode_arm_bytes(&0xe92d_4010u32.to_le_bytes()).unwrap();
    for (sp, reason) in [
        (None, Error::Unresolved),
        (Some(4), Error::Overflow),
        (
            Some(10),
            Error::Misaligned {
                address: 2,
                alignment: 4,
            },
        ),
    ] {
        let b = arm7::arm_block(&op, IRQ, |_| sp).unwrap().unwrap();
        assert_eq!(b.operand.transfer, Err(reason));
        assert_eq!(b.write_back, Some(Err(reason)));
        assert_eq!(b.words.len(), 2);
        assert!(b.words.iter().all(|w| w.bytes == Err(reason)));
    }
    let unknown = arm7::arm_block(&op, Point::arm(PC, Mode::Unknown), |_| {
        panic!("unknown bank")
    })
    .unwrap()
    .unwrap();
    assert_eq!(unknown.base, CurrentUnknown(R::SP));
    assert_eq!(unknown.words[1].register, CurrentUnknown(R::LINK));
    assert_eq!(unknown.words[1].bytes, Err(Error::Unresolved));
    // An individually valid last word does not prove a nonwrapping update.
    let boundary = arm(0xe8b0_0010, IRQ, low(0), 0xffff_fffc);
    assert_eq!(boundary.words, [word(low(4), 0xffff_fffc)]);
    assert_eq!(boundary.write_back, Some(Err(Error::Overflow)));
    let scalar = decode_arm_bytes(&0xe58d_0000u32.to_le_bytes()).unwrap();
    assert_eq!(arm7::arm_block(&scalar, IRQ, |_| None), Ok(None));
    assert_eq!(
        arm7::arm_block(&op, Point::thumb(PC, Mode::Irq), |_| None),
        Err(Error::Instruction)
    );
}

#[test]
fn known_storage_does_not_select_an_unknown_data_bank() {
    // STMIA r0,{lr}. The addressing register is shared, LR is not.
    let at = Point::arm(PC, Mode::Unknown);
    let b = arm(0xe880_4000, at, low(0), 0x100);
    assert_eq!(b.words, [word(CurrentUnknown(R::LINK), 0x100)]);
    assert_eq!(b.write_back, None);
    // STMDA r0!,{r4}. Bytes 0..3 fit, the updated base underflows.
    let b = arm(0xe820_0010, IRQ, low(0), 0);
    assert_eq!(b.words, [word(low(4), 0)]);
    assert_eq!(b.write_back, Some(Err(Error::Overflow)));
}

#[cfg(feature = "arm946e-s")]
#[test]
fn thumb_graph_projects_each_incoming_sp_and_the_correct_extra_register() {
    use arm946e_s::{Arm946EsThumb, decode_thumb_bytes};
    let at = Point::thumb(PC, Mode::Irq);
    let op = |bits: u16| decode_thumb_bytes(&bits.to_le_bytes()).unwrap();
    let sp = Location::Register(IRQ_SP);
    let graph = RegisterAnalysis::<Arm946EsThumb>::analyze_with_inputs(
        &[(PC, op(0xb510)), (PC + 2, op(0xbd10))],
        at,
        &[sp],
        &[(sp, SP)],
    )
    .unwrap();
    let push = graph.arm946_block(0).unwrap();
    let pop = graph.arm946_block(1).unwrap();
    assert_eq!(
        push.words,
        [word(low(4), 0x0300_7ef8), word(IRQ_LR, 0x0300_7efc)]
    );
    assert_eq!(
        pop.words,
        [word(low(4), 0x0300_7ef8), word(ProgramCounter, 0x0300_7efc)]
    );
    assert_eq!(push.write_back, Some(Ok(0x0300_7ef8)));
    assert_eq!(pop.write_back, Some(Ok(SP)));
}
