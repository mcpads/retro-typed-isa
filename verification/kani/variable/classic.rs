//! Reference arithmetic widens each sum before projecting the destination.
use super::branch;
use typed_isa_core::StaticSemantics;

// Zilog UM0080. DJNZ has both the decremented-B path and the exit path.
#[kani::proof]
#[kani::unwind(8)]
fn djnz() {
    use z80::{Instruction, Z80};
    let pc: u16 = kani::any();
    let d: i8 = kani::any();
    let base = i32::from(pc) + 2;
    let flow = Z80::semantics(&Instruction::Djnz(d), &pc)
        .unwrap()
        .control_flow;
    branch(flow, (base + i32::from(d)) as u16, Some(base as u16), None);
}

fn interrupt_writes(op: z80::Instruction, pc: u16) -> u8 {
    use typed_isa_core::{AccessKind::Write, AccessOccurrence::Always};
    use z80::{Location, Z80};
    let facts = Z80::semantics(&op, &pc).unwrap();
    let mut seen = 0;
    for a in &facts.location_accesses {
        let bit = match a.location {
            Location::Iff1 => 1,
            Location::Iff2 => 2,
            Location::PendingInterruptEnable => 4,
            _ => continue,
        };
        assert_eq!(a.kind, Write);
        assert_eq!(a.occurrence, Always);
        assert_eq!(seen & bit, 0);
        seen |= bit;
    }
    seen
}

// UM008011-0816, Table 1. EI and DI replace both flip-flops and
// set or clear the delay. NOP preserves the incoming flip-flops.
#[kani::proof]
#[kani::unwind(6)]
fn z80_enable() {
    use z80::Instruction::*;
    let pc = kani::any();
    assert_eq!(interrupt_writes(Ei, pc), 0b111);
    assert_eq!(interrupt_writes(Di, pc), 0b111);
    assert_eq!(interrupt_writes(Nop, pc), 0);
}

// Hudson BBS7 reads a zero-page operand before the displacement.
#[kani::proof]
#[kani::unwind(8)]
fn bbs() {
    use huc6280::{AnalysisPoint as At, HuC6280, Instruction, Operand, TState};
    let pc: u16 = kani::any();
    let d: i8 = kani::any();
    let address: u8 = kani::any();
    let base = i32::from(pc) + 3;
    let op = Instruction::from_opcode(
        0xff,
        Operand::ZeroPageRelative {
            address,
            displacement: d,
        },
    )
    .unwrap();
    let flow = HuC6280::semantics(&op, &At::new(pc, TState::Set))
        .unwrap()
        .control_flow;
    let clear = |n: i32| At::new(n as u16, TState::Clear);
    branch(flow, clear(base + i32::from(d)), Some(clear(base)), None);
}

// Hudson H8-4..5. Compare two arbitrary status bytes. Exactly the
// incoming bits that differ in the stacked images must be reported.
#[kani::proof]
#[kani::unwind(16)]
fn hudson_stacked_inputs() {
    use huc6280::{
        AnalysisPoint, HuC6280, Instruction, Location, Operand, StatusLocation::*, TState,
    };
    use typed_isa_core::{AccessKind::Read, AccessOccurrence::Always};

    let stacked = |p: u8| (p & 0xc0) | 0x10 | (p & 0xf); // NV, T=0, B=1, DIZC
    let (p, q): (u8, u8) = kani::any();
    let t = if kani::any() {
        TState::Unknown
    } else if p & 32 == 0 {
        TState::Clear
    } else {
        TState::Set
    };
    let at = AnalysisPoint::new(kani::any(), t);
    for opcode in [0x00, 0x08] {
        let op = Instruction::from_opcode(opcode, Operand::None).unwrap();
        let facts = HuC6280::semantics(&op, &at).unwrap();
        let mut inputs = 0u8;
        for a in &facts.location_accesses {
            if let (Location::Status(s), Read) = (a.location, a.kind) {
                assert_eq!(a.occurrence, Always);
                inputs |= 1
                    << match s {
                        Negative => 7,
                        Overflow => 6,
                        MemoryOperation => 5,
                        Break => 4,
                        Decimal => 3,
                        InterruptDisable => 2,
                        Zero => 1,
                        Carry => 0,
                    };
            }
        }
        assert_eq!((p ^ q) & inputs, stacked(p) ^ stacked(q));
    }
}

// Toshiba CPU900H-58. CALR retains the current register bank even when
// the PC crosses a 24-bit address boundary.
#[kani::proof]
#[kani::unwind(8)]
fn calr() {
    use tlcs900h::{AnalysisPoint as At, Instruction, MainInstruction, Tlcs900H};
    let pc = kani::any::<u32>() & 0xff_ffff;
    let bank = kani::any::<u8>() & 3;
    let d: i16 = kani::any();
    let op = Instruction::Main(MainInstruction::CallRelative(d));
    let flow = Tlcs900H::semantics(&op, &At::with_current_bank(pc, bank))
        .unwrap()
        .control_flow;
    let base = i32::try_from(pc).unwrap() + 3;
    let point = |x: i32| At::with_current_bank(x.rem_euclid(1 << 24) as u32, bank);
    branch(flow, point(base + i32::from(d)), None, Some(point(base)));
}

// M68000PRM BSR.W. PC + 2 is the base and PC + 4 is the return site.
#[kani::proof]
#[kani::unwind(8)]
fn bsr() {
    use m68000::{
        AnalysisPoint as At, BranchDisplacement, BranchKind, CodeLocation, Instruction, Mc68000,
        PrivilegeMode, SemanticError,
    };
    let pc = kani::any::<u32>() & !1;
    let d: i16 = kani::any();
    let op = Instruction::Branch {
        kind: BranchKind::Subroutine,
        displacement: BranchDisplacement::Word(d),
    };
    let point = |x| At::new(CodeLocation::new(x), PrivilegeMode::User);
    let result = Mc68000::semantics(&op, &point(pc));
    let dest = (i64::from(pc) + 2 + i64::from(d)) as u32;
    if dest % 2 != 0 {
        assert!(matches!(result, Err(SemanticError::UnalignedTarget { target }) if target == dest));
    } else {
        let at = point(dest);
        assert_eq!(at.location.bus_address(), dest % (1 << 24));
        branch(
            result.unwrap().control_flow,
            at,
            None,
            Some(point((u64::from(pc) + 4) as u32)),
        );
    }
}

// Toshiba CPU900H-90. In LDAR the selector follows the displacement.
// The address is relative to its own end, one byte before the successor.
fn ldar(wide: bool) {
    use tlcs900h::{
        AnalysisPoint as At, CurrentRegister, DestinationMemoryInstruction as Load,
        DestinationMemoryOperation, Instruction, Location, MemoryAddress, OperandSize, Reference,
        RegisterLocation, Tlcs900H,
    };
    use typed_isa_core::{AccessKind, AccessOccurrence, ControlAction, ReferenceKind};

    let pc = kani::any::<u32>() & 0xff_ffff;
    let bank = kani::any::<u8>() & 3;
    let d: i16 = kani::any();
    let register = CurrentRegister::new(kani::any::<u8>() & 7).unwrap();
    let op = Instruction::DestinationMemory(DestinationMemoryOperation {
        destination: MemoryAddress::PcRelative(d),
        instruction: if wide {
            Load::LoadAddressLong(register)
        } else {
            Load::LoadAddressWord(register)
        },
    });
    let at = At::with_current_bank(pc, bank);
    let facts = Tlcs900H::semantics(&op, &at).unwrap();
    let flow = facts.control_flow;
    assert!(matches!(flow.action, ControlAction::Continue));
    assert!(flow.delay_slot.is_none());
    assert_eq!(
        flow.fallthrough,
        Some(At::with_current_bank((pc + 5) % (1 << 24), bank))
    );

    let expected = (i64::from(pc) + 4 + i64::from(d)).rem_euclid(1 << 24);
    let [reference] = facts.static_references.as_slice() else {
        panic!("expected one address")
    };
    assert_eq!(reference.target, Reference::Address(expected as u32));
    assert_eq!(reference.kind, ReferenceKind::Address);
    assert_eq!(reference.occurrence, AccessOccurrence::Always);

    let [write] = facts.location_accesses.as_slice() else {
        panic!("expected one destination")
    };
    assert_eq!(
        write.location,
        Location::Register(RegisterLocation::Current {
            bank: at.current_bank,
            register,
            size: if wide {
                OperandSize::Long
            } else {
                OperandSize::Word
            }
        })
    );
    assert_eq!(write.kind, AccessKind::Write);
    assert_eq!(write.occurrence, AccessOccurrence::Always);
}

// Splitting the two selector classes avoids a symbolic instruction
// variant when the semantic path collects memory and register facts.
#[kani::proof]
#[kani::unwind(6)]
fn ldar_word() {
    ldar(false);
}

#[kani::proof]
#[kani::unwind(6)]
fn ldar_long() {
    ldar(true);
}

// Hudson S8-88..100. The six operand bytes are three independent
// little-endian words. A zero length has its own physical encoding.
#[kani::proof]
#[kani::unwind(8)]
fn huc_block_fields() {
    use huc6280::{AddressingMode::BlockTransfer, HuC6280, Instruction, Mnemonic::*, Operand};
    use typed_isa_core::{InlineEncode, TypedIsa, UnplacedEncode};
    let (source, destination, length): (u16, u16, u16) = kani::any();
    let operands = Operand::BlockTransfer {
        source,
        destination,
        length,
    };
    for (code, operation) in [
        (0x73, Tii),
        (0xc3, Tdd),
        (0xd3, Tin),
        (0xe3, Tia),
        (0xf3, Tai),
    ] {
        let wire = [
            code,
            source as u8,
            (source >> 8) as u8,
            destination as u8,
            (destination >> 8) as u8,
            length as u8,
            (length >> 8) as u8,
        ];
        let expected = Instruction::from_opcode(code, operands).unwrap();
        assert!(expected.mnemonic() == operation && expected.addressing_mode() == BlockTransfer);
        assert!(expected.operand() == operands);
        assert!(huc6280::encode_bytes(&expected).unwrap().as_slice() == wire);
        assert!(HuC6280::with_encoded(&expected, &0x8000, |bytes| bytes == wire).unwrap());
        assert!(HuC6280::with_unplaced(&expected, |bytes| bytes == wire).unwrap());
        let encoded = HuC6280::encode_one(&expected, &0x8000).unwrap();
        assert!(encoded.as_slice() == wire);
        let decoded = HuC6280::decode_one(&wire, &0x8000).unwrap();
        assert!(decoded.source().as_slice() == wire);
        assert!(*decoded.instruction() == expected);
    }
}

// Toshiba CPU900H-21, -57, -85, -166. The two address bytes
// supply all of the destination. Only CALL saves PC+3.
fn absolute_tlcs(call: bool) {
    use tlcs900h::{AnalysisPoint, CurrentBank, Instruction, MainInstruction, Tlcs900H};
    let pc = kani::any::<u32>() & 0xff_ffff;
    let current_bank = if kani::any() {
        CurrentBank::Known(kani::any::<u8>() & 3)
    } else {
        CurrentBank::Unknown
    };
    let at = |location| AnalysisPoint {
        location,
        current_bank,
    };
    let target: u16 = kani::any();
    let i = Instruction::Main(if call {
        MainInstruction::CallDirect16(target)
    } else {
        MainInstruction::JumpDirect16(target)
    });
    let f = Tlcs900H::semantics(&i, &at(pc)).unwrap();
    assert!(f.static_references.is_empty());
    branch(
        f.control_flow,
        at(u32::from(target)),
        None,
        call.then_some(at((pc + 3) % (1 << 24))),
    );
}

// Keep the selected opcode concrete on the stack-collecting path.
#[kani::proof]
#[kani::unwind(8)]
fn absolute_tlcs_call() {
    absolute_tlcs(true);
}

#[kani::proof]
#[kani::unwind(8)]
fn absolute_tlcs_jump() {
    absolute_tlcs(false);
}

// CPU900H-57, -85 and Appendix C. Absolute 24-bit addresses have a
// different selector from the 16-bit forms, even for low destinations.
#[kani::proof]
#[kani::unwind(6)]
fn tlcs_long_targets() {
    use tlcs900h::{EncodeError, Instruction, MainInstruction, Tlcs900H};
    use typed_isa_core::{InlineEncode, TypedIsa, UnplacedEncode};

    let address: u32 = kani::any();
    for (code, main) in [
        (0x1b, MainInstruction::JumpDirect24(address)),
        (0x1d, MainInstruction::CallDirect24(address)),
    ] {
        let op = Instruction::Main(main);
        let raw = tlcs900h::encode_bytes(&op);
        let placed = Tlcs900H::encode_one(&op, &0);
        if address >= 1 << 24 {
            let invalid = |err| matches!(err, EncodeError::ValueOutOfRange { bits: 24, value, .. } if value == address);
            assert!(invalid(raw.unwrap_err()));
            assert!(invalid(placed.unwrap_err()));
            assert!(invalid(
                Tlcs900H::with_unplaced(&op, |_| panic!("invalid operand")).unwrap_err()
            ));
            assert!(invalid(
                Tlcs900H::with_encoded(&op, &0, |_| panic!("invalid operand")).unwrap_err()
            ));
        } else {
            let wire = [
                code,
                address as u8,
                (address / 256) as u8,
                (address / 65536) as u8,
            ];
            assert!(raw.unwrap().as_slice() == wire);
            assert!(placed.unwrap().as_slice() == wire);
            assert!(Tlcs900H::with_unplaced(&op, |bytes| bytes == wire).unwrap());
            assert!(Tlcs900H::with_encoded(&op, &0, |bytes| bytes == wire).unwrap());
            assert!(
                Tlcs900H::with_decoded(&wire, &0, |decoded, bytes| decoded == op && bytes == wire)
                    .unwrap()
            );
        }
    }
}

// Zilog UM008011 pp. 295–316. A, the low immediate and BC vary
// independently. Model the B decrement as a full bus subtraction.
#[kani::proof]
fn z80_port_lines() {
    use z80::PortAddress::*;
    let a: u8 = kani::any();
    let bc: u16 = kani::any();
    let low: u8 = kani::any();
    let immediate = AccumulatorHighImmediateLow(low).resolve(a, bc);
    assert!(immediate == 256 * u16::from(a) + u16::from(low));
    assert!(Bc.resolve(a, bc) == bc);
    let block = DecrementedBHighCLow.resolve(a, bc);
    assert!(block == (i32::from(bc) - 256) as u16);
    assert!(block != bc);
}

// UM0080, BIT b,(IX+d) and BIT b,(IY+d). Supply the manual's bytes
// separately to both sides. An invalid selector is not a masked bit number.
#[kani::proof]
#[kani::unwind(8)]
fn z80_indexed_bit() {
    use typed_isa_core::{EncodeIntoError, InlineEncode, TypedIsa, UnplacedEncode};
    use z80::{EncodeError, IndexRegister, Instruction, Z80};
    let bit: u8 = kani::any();
    let d: i8 = kani::any();
    let pc: u16 = kani::any();
    let (index, prefix) = if kani::any() {
        (IndexRegister::Ix, 0xdd)
    } else {
        (IndexRegister::Iy, 0xfd)
    };
    let op = Instruction::BitIxDisp(bit, index, d);
    let mut output = [0xa5; 4];
    let owned = z80::encode_bytes(&op);
    let placed = Z80::encode_one(&op, &pc);
    let written = Z80::encode_into(&op, &pc, &mut output);
    let lent = Z80::with_unplaced(&op, |bytes| <[u8; 4]>::try_from(bytes).unwrap());
    if bit < 8 {
        let fields = [0x46, 0x4e, 0x56, 0x5e, 0x66, 0x6e, 0x76, 0x7e];
        let reference = [prefix, 0xcb, d as u8, fields[usize::from(bit)]];
        assert_eq!(z80::decode_bytes(&reference).unwrap().instruction(), &op);
        assert_eq!(owned.unwrap().as_slice(), reference);
        assert_eq!(placed.unwrap().as_slice(), reference);
        assert_eq!(written.unwrap().get(), 4);
        assert_eq!(output, reference);
        assert_eq!(lent.unwrap(), reference);
    } else {
        let err = EncodeError::BitIndexOutOfRange { bit };
        assert_eq!(owned.unwrap_err(), err);
        assert_eq!(placed.unwrap_err(), err);
        assert_eq!(lent.unwrap_err(), err);
        assert_eq!(written, Err(EncodeIntoError::Encode(err)));
        assert_eq!(output, [0xa5; 4]);
    }
}
