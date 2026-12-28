//! Intel 80386 PRM §§2.5, 17.1–17.2 and ADD. Prefix order, ModR/M
//! fields and the SIB scale ignored on index 100 are distinct byte inputs.
use super::check;
use crate::intel_map::address::{address, register};
use i386::{
    AddressSize, AnalysisPoint, BinaryOperation, CodeLocation,
    CodeMode::{self, Code16, Code32},
    EffectiveAddress as Ea, I386Code16, I386Code32, Instruction, InterruptState, Location,
    MemoryExtent, MemoryOperand, MemoryWidth as Width, OffsetAddress, Operand, Operation, Prefix,
    PrefixSequence,
    SegmentRegister::{self, *},
    SegmentSelection,
};
use typed_isa_core::{AccessKind, StaticSemantics};

const PC: CodeLocation = CodeLocation::new(0x23, 0x1000);
const ADD: Operation = Operation::Binary(BinaryOperation::Add);

fn access(i: &Instruction, ea: Ea, segment: SegmentRegister, width: Width, writes: bool) {
    let at = AnalysisPoint::new(PC, InterruptState::Enabled, AddressSize::Bits16);
    let facts = match i.code_mode() {
        Code16 => I386Code16::semantics(i, &at),
        Code32 => I386Code32::semantics(i, &at),
    }
    .unwrap();
    let mut kinds = [0; 2];
    for a in facts.location_accesses {
        if let Location::Memory(m) = a.location {
            assert_eq!(
                m.segment,
                if segment == Cs {
                    SegmentSelection::CurrentCode(0x23)
                } else {
                    SegmentSelection::Register(segment)
                }
            );
            assert_eq!(m.offset, OffsetAddress::Effective(ea));
            assert_eq!(m.extent, MemoryExtent::Operand(width));
            kinds[usize::from(a.kind == AccessKind::Write)] += 1;
        }
    }
    assert_eq!(kinds, [1, usize::from(writes)]);
}

fn forms(mode: CodeMode, prefix: &[(u8, Prefix)], segment: Option<SegmentRegister>) -> usize {
    let input: Vec<_> = prefix.iter().map(|p| p.0).collect();
    let prefixes = PrefixSequence::new(prefix.iter().map(|p| p.1).collect()).unwrap();
    let dword = (mode == Code32) ^ input.contains(&0x66);
    let wide = (mode == Code32) ^ input.contains(&0x67);
    let mut count = 0;
    for mr in 0..=255u8 {
        let (md, reg, rm) = (mr >> 6, (mr >> 3) & 7, mr & 7);
        let has_sib = wide && md != 3 && rm == 4;
        for sib in 0..=if has_sib { 255u8 } else { 0 } {
            let mut tail = vec![mr];
            let memory = (md != 3).then(|| address(wide, md, rm, sib, &mut tail));
            for opcode in 0..=3 {
                count += 1;
                let width = if opcode & 1 == 0 {
                    Width::Byte
                } else if dword {
                    Width::Doubleword
                } else {
                    Width::Word
                };
                let r = register(reg, width);
                let m = match memory {
                    Some((ea, _)) => Operand::Memory(MemoryOperand::new(width, segment, ea)),
                    None => register(rm, width),
                };
                let dest = opcode < 2;
                let operands = if dest { vec![m, r] } else { vec![r, m] };
                let mut bytes = input.clone();
                bytes.push(opcode);
                bytes.extend_from_slice(&tail);
                let instruction = Instruction::new(mode, prefixes.clone(), ADD, operands.clone())
                    .unwrap_or_else(|e| panic!("{mode:?} {bytes:02x?} {e:?}"));
                assert_eq!(instruction.operands(), operands);
                assert_eq!(instruction.operation(), ADD);
                assert_eq!(instruction.prefixes(), &prefixes);
                assert_eq!(instruction.code_mode(), mode);
                if let Some((ea, default)) = memory {
                    access(&instruction, ea, segment.unwrap_or(default), width, dest);
                }
                // ADD reg,reg has two spellings. No-index SIB has four.
                // Independently predict the constructor's canonical spelling,
                // AND test the physical spelling even when it is an alias.
                let mut canonical = bytes.clone();
                if md == 3 && !dest {
                    canonical[input.len()] = opcode - 2;
                    canonical[input.len() + 1] = 0xc0 | rm << 3 | reg;
                }
                if has_sib && sib & 0x38 == 0x20 {
                    canonical[input.len() + 2] &= 0x3f;
                }
                if canonical != bytes {
                    let decoded = i386::decode_bytes(&bytes, mode).unwrap();
                    let seen = decoded.instruction();
                    assert_eq!(decoded.source_bytes(), bytes);
                    assert_eq!(seen.operation(), ADD);
                    assert_eq!(seen.code_mode(), mode);
                    assert_eq!(seen.operands(), operands);
                    assert_eq!(seen.prefixes(), &prefixes);
                    assert_eq!(i386::encode_bytes(seen).unwrap(), bytes);
                }
                match mode {
                    Code16 => check::<I386Code16>(PC, &canonical, instruction),
                    Code32 => check::<I386Code32>(PC, &canonical, instruction),
                }
            }
        }
    }
    count
}

#[test]
fn add_prefix_permutations_modrm_and_sib() {
    let o = (0x66, Prefix::OperandSizeOverride);
    let a = (0x67, Prefix::AddressSizeOverride);
    for mode in [Code16, Code32] {
        let mut count = 0;
        for sizes in [&[][..], &[o], &[a], &[o, a], &[a, o]] {
            count += forms(mode, sizes, None);
            for (byte, seg) in [
                (0x26, Es),
                (0x2e, Cs),
                (0x36, Ss),
                (0x3e, Ds),
                (0x64, Fs),
                (0x65, Gs),
            ] {
                for at in 0..=sizes.len() {
                    let mut prefix = sizes.to_vec();
                    prefix.insert(at, (byte, Prefix::Segment(seg)));
                    count += forms(mode, &prefix, Some(seg));
                }
            }
        }
        // Per mode 20 orders without and 51 with address-size override.
        let n32 = if mode == Code16 { 51 } else { 20 };
        assert_eq!(count, 4 * (71 * 256 + n32 * 3 * 8 * 255));
    }
}
