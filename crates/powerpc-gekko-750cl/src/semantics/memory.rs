//! Gekko and 750CL transfer rules. Width and direction come from the
//! instruction form. The encoded operands supply counts and GQR selectors.
use super::*;

pub(super) fn transfer(instruction: &Instruction) -> Option<(AccessKind, MemoryWidth)> {
    use AccessKind::{Read, Write};
    use InstructionForm::*;
    use MemoryWidth::{CacheBlock, Known, Sequence, XerSelectedSequence};
    let form = instruction.form();
    let operands = instruction.operands();
    Some(match form {
        Lbz | Lbzu | Lbzux | Lbzx => (Read, Known(1)),
        Stb | Stbu | Stbux | Stbx => (Write, Known(1)),
        Lha | Lhau | Lhaux | Lhax | Lhbrx | Lhz | Lhzu | Lhzux | Lhzx => (Read, Known(2)),
        Sth | Sthbrx | Sthu | Sthux | Sthx => (Write, Known(2)),
        Lfs | Lfsu | Lfsux | Lfsx | Lwarx | Lwbrx | Lwz | Lwzu | Lwzux | Lwzx | Eciwx => {
            (Read, Known(4))
        }
        Stfiwx | Stfs | Stfsu | Stfsux | Stfsx | Stw | Stwbrx | Stwcx_ | Stwu | Stwux | Stwx
        | Ecowx => (Write, Known(4)),
        Lfd | Lfdu | Lfdux | Lfdx => (Read, Known(8)),
        Stfd | Stfdu | Stfdux | Stfdx => (Write, Known(8)),
        Lmw | Stmw => {
            let Operand::GeneralRegister(first) = operands[0] else {
                unreachable!()
            };
            (
                if form == Lmw { Read } else { Write },
                Sequence((32 - first.value()) * 4),
            )
        }
        Lswi | Stswi => {
            let Operand::StringByteCount(count) = operands[2] else {
                unreachable!()
            };
            (
                if form == Lswi { Read } else { Write },
                Sequence(count.bytes()),
            )
        }
        Lswx => (Read, XerSelectedSequence),
        Stswx => (Write, XerSelectedSequence),
        PsqL | PsqLu | PsqLux | PsqLx | PsqSt | PsqStu | PsqStux | PsqStx => {
            let [
                ..,
                Operand::PairedSingleWidth(width),
                Operand::QuantizationRegister(register),
            ] = operands
            else {
                unreachable!()
            };
            let (kind, source) = if matches!(form, PsqL | PsqLu | PsqLux | PsqLx) {
                (Read, QuantizationSource::Load(*register))
            } else {
                (Write, QuantizationSource::Store(*register))
            };
            (
                kind,
                MemoryWidth::Quantized {
                    width: *width,
                    source,
                },
            )
        }
        Dcbt | Dcbtst => (Read, CacheBlock),
        Dcbf | Dcbi | Dcbst | Dcbz | DcbzL | Icbi => (Write, CacheBlock),
        _ => return None,
    })
}

pub(super) fn accesses(
    instruction: &Instruction,
    (kind, width): (AccessKind, MemoryWidth),
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    use AccessOccurrence::{Always, Conditional};
    use InstructionForm::*;
    let form = instruction.form();
    let address = memory_address(instruction);
    let memory = Location::Memory(MemoryLocation { address, width });
    let base = match address {
        MemoryAddress::BaseOffset { base, .. } => base,
        MemoryAddress::BaseIndex { base, index } => {
            read(accesses, Location::GeneralRegister(index), Always);
            base
        }
        MemoryAddress::EvictedCacheBlock { .. } => unreachable!("effective address"),
    };
    if let Some(base) = base {
        read(accesses, Location::GeneralRegister(base), Always);
    }

    if width == MemoryWidth::CacheBlock {
        cache_accesses(accesses, form, address, kind);
        return;
    }
    if matches!(form, Eciwx | Ecowx) {
        read(
            accesses,
            Location::SpecialPurposeRegister(SpecialPurposeRegister::ExternalAccess),
            Always,
        );
    }
    if form == Lwarx {
        write(
            accesses,
            Location::Implicit(ImplicitState::Reservation),
            Always,
        );
    } else if form == Stwcx_ {
        // The fixed record form also writes CR0 through modifier_accesses.
        read_write(accesses, Location::Implicit(ImplicitState::Reservation));
    }
    if let Some(index) = crate::instruction::update_base_index(form) {
        write_operand(accesses, instruction.operands()[index]);
    }
    let load = kind == AccessKind::Read;
    let data = instruction.operands()[0];
    let data_location = match width {
        MemoryWidth::Sequence(n) => {
            let Operand::GeneralRegister(first) = data else {
                unreachable!()
            };
            // LSWI clears unused low bytes in the last destination GPR.
            let byte_len = if load { n.div_ceil(4) * 4 } else { n };
            Location::GeneralRegisterRange { first, byte_len }
        }
        MemoryWidth::XerSelectedSequence => {
            let Operand::GeneralRegister(first) = data else {
                unreachable!()
            };
            read(
                accesses,
                Location::IntegerExceptionField(IntegerExceptionField::StringByteCount),
                Always,
            );
            Location::GeneralRegisterRangeSelectedByXer { first }
        }
        MemoryWidth::Quantized { source, width } => {
            read(accesses, Location::QuantizationFields(source), Always);
            let Operand::FloatingRegister(reg) = data else {
                unreachable!("quantized transfer has a floating register")
            };
            // W=1 stores only PS0. A W=1 load also sets PS1 to 1.0.
            if !load && width == PairedSingleWidth::Single {
                Location::PairedSingle(reg, PairedSingleLane::Ps0)
            } else {
                Location::FloatingRegister(reg)
            }
        }
        MemoryWidth::Known(_) => operand_location(data).expect("scalar transfer has a register"),
        MemoryWidth::CacheBlock => unreachable!(),
    };
    // XER[25:31] can be zero. LSWX then leaves rD undefined.
    let transfer_occurrence = if width == MemoryWidth::XerSelectedSequence || form == Stwcx_ {
        Conditional
    } else {
        Always
    };
    access(accesses, memory, kind, transfer_occurrence);
    // stwcx. computes EA even if the reservation fails. If rS also
    // contributes to EA, its unguarded read already covers the store.
    if form == Stwcx_
        && accesses
            .iter()
            .any(|a| a.location == data_location && a.kind == AccessKind::Read)
    {
        return;
    }
    access(
        accesses,
        data_location,
        if load {
            AccessKind::Write
        } else {
            AccessKind::Read
        },
        transfer_occurrence,
    );

    if let MemoryAddress::BaseOffset { base: None, offset } = address {
        let address = offset as i32 as u32;
        let (target, kind) = match width {
            MemoryWidth::Known(byte_len) | MemoryWidth::Sequence(byte_len) => (
                Reference::Memory { address, byte_len },
                if load {
                    ReferenceKind::Read
                } else {
                    ReferenceKind::Write
                },
            ),
            _ => (Reference::Address(address), ReferenceKind::Address),
        };
        references.push(StaticReference {
            target,
            kind,
            occurrence: transfer_occurrence,
        });
    }
}

// IBM Gekko table 2-57, 750CL tables 2-60/65, §§3.5.1 and 9.2.2.
fn cache_accesses(
    accesses: &mut Vec<LocationAccess<Location>>,
    form: InstructionForm,
    address: MemoryAddress,
    kind: AccessKind,
) {
    use AccessOccurrence::Conditional;
    use InstructionForm::*;
    use SpecialPurposeRegister::{HardwareImplementation0, HardwareImplementation2};

    let state = Location::Implicit(ImplicitState::Cache);
    if form == Icbi {
        // Virtual index only. Invalidate every way without a tag test.
        write(accesses, state, AccessOccurrence::Always);
        return;
    }
    // Data-cache instructions to a direct-store segment can be no-ops.
    // HID0 controls enable, broadcast or hints. HID2 selects locked
    // cache behavior. A DCBZ_L hit also sets its sticky DCHERR bit.
    let hid2 = Location::SpecialPurposeRegister(HardwareImplementation2);
    read(
        accesses,
        Location::SpecialPurposeRegister(HardwareImplementation0),
        Conditional,
    );
    read(accesses, hid2, Conditional);
    read(accesses, state, Conditional);
    write(accesses, state, Conditional);
    if form == DcbzL {
        write(accesses, hid2, Conditional);
    }
    if form == Dcbi {
        return; // Discard even modified data.
    }
    let block = |address| {
        Location::Memory(MemoryLocation {
            address,
            width: MemoryWidth::CacheBlock,
        })
    };
    // A push returns the addressed block, a touch can fetch it,
    // and a zero establishes it without fetching its prior contents.
    access(accesses, block(address), kind, Conditional);
    if matches!(form, Dcbz | Dcbt | Dcbtst) {
        let MemoryAddress::BaseIndex { base, index } = address else {
            unreachable!("cache instruction uses indexed address")
        };
        // A normal allocation may displace an unrelated dirty block.
        // DCBZ_L allocates in the locked partition without a bus push.
        let victim = MemoryAddress::EvictedCacheBlock { base, index };
        write(accesses, block(victim), Conditional);
    }
}

fn memory_address(instruction: &Instruction) -> MemoryAddress {
    use Operand::{GeneralRegister as R, MemoryOffset, SignedImmediate, StringByteCount};
    let base = |r: GeneralRegister| (r.value() != 0).then_some(r);
    match *instruction.operands() {
        [_, R(ra), StringByteCount(_)] => MemoryAddress::BaseOffset {
            base: base(ra),
            offset: 0,
        },
        [_, MemoryOffset(offset) | SignedImmediate(offset), R(ra), ..] => {
            MemoryAddress::BaseOffset {
                base: base(ra),
                offset,
            }
        }
        [_, R(ra), R(index), ..] | [R(ra), R(index)] => MemoryAddress::BaseIndex {
            base: base(ra),
            index,
        },
        _ => unreachable!("validated memory operands"),
    }
}
