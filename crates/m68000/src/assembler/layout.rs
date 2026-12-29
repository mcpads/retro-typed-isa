//! Layout for a contiguous sequence with fixed instructions and symbolic branches.
use super::{AssemblerError, BranchSize, Node, add_length};
use crate::{BranchDisplacement, Instruction, OperandKind, encode_bytes};
use std::{collections::BTreeMap, ops::RangeInclusive};

pub(super) struct Layout<'a> {
    labels: BTreeMap<&'a str, u32>,
    lengths: Vec<usize>,
}

impl<'a> Layout<'a> {
    pub(super) fn new(nodes: &'a [Node], origin: u32) -> Result<Self, AssemblerError> {
        let mut layout = Self {
            labels: BTreeMap::new(),
            lengths: Vec::with_capacity(nodes.len()),
        };
        let mut automatic = Vec::new();
        let mut address = origin;
        for (node_index, node) in nodes.iter().enumerate() {
            let len = match node {
                Node::Label(label) => {
                    if layout.labels.insert(label, address).is_some() {
                        return Err(AssemblerError::DuplicateLabel {
                            label: label.clone(),
                        });
                    }
                    0
                }
                Node::Instruction(instruction) => encode_bytes(instruction)?.len(),
                Node::Branch {
                    size: BranchSize::Auto,
                    label,
                    ..
                } => {
                    automatic.push((node_index, address, label));
                    2
                }
                Node::Branch {
                    size: BranchSize::Byte,
                    ..
                } => 2,
                Node::Branch {
                    size: BranchSize::Word,
                    ..
                }
                | Node::DecrementBranch { .. } => 4,
            };
            layout.lengths.push(len);
            address = add_length(origin, address, len, node_index)?;
        }
        if automatic.is_empty() {
            return Ok(layout);
        }
        if let Some(node_index) = nodes.iter().position(untracked_relative) {
            return Err(AssemblerError::UntrackedPcRelative { node_index });
        }

        // Start at the least lengths. Growing an intervening instruction can
        // only increase a nonzero distance in magnitude. A zero byte field
        // names the next instruction, so only widening the branch itself can
        // change it. Each forced promotion is therefore permanent.
        let mut pending = Vec::new();
        let mut short = Vec::new();
        for (index, source, label) in automatic {
            let target = layout.target(label)?;
            if let Some(displacement) = byte_displacement(source, target) {
                short.push(Candidate {
                    index,
                    source,
                    target,
                    displacement,
                });
            } else {
                layout.lengths[index] = 4;
                pending.push(source);
            }
        }
        if !pending.is_empty() {
            widen_crossings(&mut layout.lengths, &mut short, pending);
            // Rebuild final label locations before lowering any displacement,
            // including fixed words and DBcc. Recheck the two address limits.
            address = origin;
            for (index, node) in nodes.iter().enumerate() {
                if let Node::Label(label) = node {
                    layout.labels.insert(label, address);
                }
                address = add_length(origin, address, layout.lengths[index], index)?;
            }
        }
        Ok(layout)
    }

    fn target(&self, label: &str) -> Result<u32, AssemblerError> {
        self.labels
            .get(label)
            .copied()
            .ok_or_else(|| AssemblerError::UndefinedLabel {
                label: label.to_owned(),
            })
    }

    pub(super) fn branch(
        &self,
        index: usize,
        address: u32,
        label: &str,
    ) -> Result<BranchDisplacement, AssemblerError> {
        if self.lengths[index] == 2 {
            let target = self.target(label)?;
            byte_displacement(address, target)
                .map(BranchDisplacement::Byte)
                .ok_or(AssemblerError::ByteBranchOutOfRange { address, target })
        } else {
            self.word(address, label).map(BranchDisplacement::Word)
        }
    }

    pub(super) fn word(&self, address: u32, label: &str) -> Result<i16, AssemblerError> {
        let target = self.target(label)?;
        word_displacement(address, target)
            .ok_or(AssemblerError::BranchOutOfRange { address, target })
    }
}

fn untracked_relative(node: &Node) -> bool {
    let Node::Instruction(instruction) = node else {
        return false;
    };
    let form = instruction.form();
    matches!(
        instruction,
        Instruction::Branch { .. } | Instruction::DecrementBranch { .. }
    ) || [form.source, form.destination].into_iter().any(|operand| {
        matches!(
            operand,
            Some(OperandKind::ProgramCounterDisplacement | OperandKind::ProgramCounterIndex)
        )
    })
}

// Instruction extent and PC+2 have already been checked by add_length.
// Keep both logical addresses intact, even across a 24-bit bus boundary.
pub(super) fn byte_displacement(address: u32, target: u32) -> Option<i8> {
    i8::try_from(i64::from(target) - i64::from(address) - 2)
        .ok()
        .filter(|&disp| disp != 0)
}

pub(super) fn word_displacement(address: u32, target: u32) -> Option<i16> {
    i16::try_from(i64::from(target) - i64::from(address) - 2).ok()
}

struct Candidate {
    index: usize,
    // These locations stay in the original all-short coordinate system.
    source: u32,
    target: u32,
    // The signed field includes every widening processed so far.
    displacement: i8,
}

// An initially encodable branch has target in [source - 126, source + 129].
// Only sites strictly before the higher endpoint can move one endpoint alone.
pub(super) fn window(at: u32) -> RangeInclusive<u32> {
    at.saturating_sub(128)..=at.saturating_add(128)
}

pub(super) fn adjusted(source: u32, target: u32, displacement: i8, at: u32) -> Option<i8> {
    if (source..target).contains(&at) {
        displacement.checked_add(2)
    } else if (target..source).contains(&at) {
        displacement.checked_sub(2)
    } else {
        Some(displacement)
    }
}

fn widen_crossings(lengths: &mut [usize], short: &mut [Candidate], mut pending: Vec<u32>) {
    while let Some(at) = pending.pop() {
        let range = window(at);
        let first = short.partition_point(|site| site.source < *range.start());
        for site in &mut short[first..] {
            if site.source > *range.end() {
                break;
            }
            if lengths[site.index] == 4 {
                continue;
            }
            if let Some(next) = adjusted(site.source, site.target, site.displacement, at) {
                site.displacement = next;
            } else {
                lengths[site.index] = 4;
                pending.push(site.source);
            }
        }
    }
}
