//! Sony ALLEGREX Instruction Manual pp. 13–18, 22–23, 31–32 and
//! 44–46. Check adjacent instruction words during assembly and
//! reached slots during propagation.
use super::{
    AccessKind, AccessOccurrence, AnalysisPoint, GeneralRegister as R, Instruction as I, Location,
    LocationAccess, SemanticError, VfpuOperands, instruction_accesses, write_gpr,
};

fn protected(transfer: &I) -> Option<(R, Option<R>)> {
    match *transfer {
        I::Jump { link: true, .. } | I::SignBranch { link: true, .. } => Some((R::RA, None)),
        I::JumpRegister {
            source,
            link: Some(link),
        } => Some((link, Some(source))),
        _ => None,
    }
}

fn is_transfer(i: &I) -> bool {
    matches!(
        i,
        I::Jump { .. }
            | I::JumpRegister { .. }
            | I::EqualityBranch { .. }
            | I::SignBranch { .. }
            | I::FloatingBranch { .. }
    ) || matches!(i, I::Vfpu(v) if matches!(v.operands(), VfpuOperands::Branch { .. }))
}

pub(super) fn validate(
    transfer: &I,
    slot: &I,
    accesses: &[LocationAccess<Location>],
) -> Result<(), SemanticError> {
    // A statically annulled branch is still a branch instruction when
    // placed in someone else's executed slot.
    if is_transfer(slot) {
        return Err(SemanticError::TransferInDelaySlot);
    }
    if matches!(transfer, I::FloatingBranch { .. })
        && matches!(
            slot,
            I::FloatingControlTransfer {
                to_control: true,
                ..
            }
        )
    {
        return Err(SemanticError::FloatingControlInBranchSlot);
    }
    if let Some((link, target)) = protected(transfer) {
        for access in accesses {
            if access.kind == AccessKind::Write
                && let Location::GeneralRegister(register) = access.location
                && (register == link || Some(register) == target)
            {
                return Err(SemanticError::DelaySlotWrite { register });
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_assembly(
    transfer: &I,
    slot: &I,
    point: AnalysisPoint,
) -> Result<(), SemanticError> {
    if !is_transfer(transfer) {
        return Ok(());
    }
    let mut accesses = Vec::new();
    if protected(transfer).is_some() {
        // Only possible GPR writes matter. Neither an incoming VFPU
        // prefix stack nor the availability of a CP0 register is required.
        if let I::SystemControlTransfer {
            to_control,
            general,
            ..
        } = *slot
        {
            if !to_control {
                write_gpr(&mut accesses, general, AccessOccurrence::Always);
            }
        } else {
            instruction_accesses(slot, point, &mut accesses, &mut Vec::new())?;
        }
    }
    validate(transfer, slot, &accesses)
}
