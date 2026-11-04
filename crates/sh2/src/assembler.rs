use std::collections::BTreeMap;
use typed_isa_core::StaticSemantics;

use thiserror::Error;
use typed_isa_core::InstructionBytes;

use crate::encoder::{EncodeError, VerifyError, encode_word, verify_placed_program};
use crate::instruction::Instruction;

/// Label-resolving assembler for typed SH-2 instructions.
///
/// Branch displacements are resolved after placement. Delayed branches must
/// have a following instruction that is legal in an SH-2 delay slot.
#[derive(Debug, Clone, Default)]
pub struct Assembler {
    nodes: Vec<Node>,
}

impl Assembler {
    /// Creates an empty assembler program.
    pub fn new() -> Self {
        Self::default()
    }

    /// Declares `name` at the current instruction address.
    pub fn label(&mut self, name: impl Into<String>) -> &mut Self {
        self.nodes.push(Node::Label(name.into()));
        self
    }

    /// Appends one semantic instruction.
    pub fn emit(&mut self, instruction: Instruction) -> &mut Self {
        self.nodes.push(Node::Instruction(instruction));
        self
    }

    /// Appends all semantic instructions from `instructions`.
    pub fn emit_all(&mut self, instructions: impl IntoIterator<Item = Instruction>) -> &mut Self {
        self.nodes
            .extend(instructions.into_iter().map(Node::Instruction));
        self
    }

    /// Appends `bt label`.
    pub fn bt(&mut self, label: impl Into<String>) -> &mut Self {
        self.branch(LabelBranch::Bt, label)
    }

    /// Appends `bf label`.
    pub fn bf(&mut self, label: impl Into<String>) -> &mut Self {
        self.branch(LabelBranch::Bf, label)
    }

    /// Appends delayed `bt/s label`.
    pub fn bts(&mut self, label: impl Into<String>) -> &mut Self {
        self.branch(LabelBranch::Bts, label)
    }

    /// Appends delayed `bf/s label`.
    pub fn bfs(&mut self, label: impl Into<String>) -> &mut Self {
        self.branch(LabelBranch::Bfs, label)
    }

    /// Appends unconditional delayed `bra label`.
    pub fn bra(&mut self, label: impl Into<String>) -> &mut Self {
        self.branch(LabelBranch::Bra, label)
    }

    /// Appends delayed subroutine branch `bsr label`.
    pub fn bsr(&mut self, label: impl Into<String>) -> &mut Self {
        self.branch(LabelBranch::Bsr, label)
    }

    fn branch(&mut self, branch: LabelBranch, label: impl Into<String>) -> &mut Self {
        self.nodes.push(Node::Branch {
            branch,
            label: label.into(),
        });
        self
    }

    /// Resolves labels and encodes the complete program at `origin`.
    ///
    /// Branch alignment and reach, delay-slot legality, and semantic byte
    /// round trips are checked after placement.
    pub fn assemble(
        &self,
        origin: crate::CodeLocation,
    ) -> Result<AssembledProgram, AssemblerError> {
        if origin & 1 != 0 {
            return Err(AssemblerError::UnalignedOrigin { origin });
        }
        let mut resolved_labels = Vec::new();
        let labels = self.collect_labels(origin)?;
        let mut instructions = Vec::new();
        for node in &self.nodes {
            let address = address_for(origin, instructions.len())?;
            let instruction = match node {
                Node::Label(label) => {
                    resolved_labels.push(typed_isa_core::ResolvedLabel {
                        name: label.clone(),
                        offset: instructions.len() * 2,
                        location: labels[label],
                    });
                    continue;
                }
                Node::Instruction(instruction) => *instruction,
                Node::Branch { branch, label } => {
                    let target =
                        *labels
                            .get(label)
                            .ok_or_else(|| AssemblerError::UndefinedLabel {
                                label: label.clone(),
                            })?;
                    branch.resolve(address, target)?
                }
            };
            instructions.push(instruction);
        }

        for (index, instruction) in instructions.iter().enumerate() {
            if !instruction.has_delay_slot() {
                continue;
            }
            let branch_address = address_for(origin, index)?;
            let Some(delay_slot) = instructions.get(index + 1) else {
                return Err(AssemblerError::MissingDelaySlot { branch_address });
            };
            if delay_slot.is_illegal_delay_slot() {
                return Err(AssemblerError::IllegalDelaySlot {
                    branch_address,
                    slot_address: address_for(origin, index + 1)?,
                    instruction: *delay_slot,
                });
            }
        }

        let mut words = Vec::with_capacity(instructions.len());
        let mut bytes = Vec::with_capacity(instructions.len() * 2);
        let mut instruction_spans = Vec::with_capacity(instructions.len());
        for (index, instruction) in instructions.iter().enumerate() {
            let word = encode_word(instruction).map_err(AssemblerError::Encode)?;
            let encoded = word.to_be_bytes();
            words.push(word);
            instruction_spans.push(InstructionSpan {
                offset: bytes.len(),
                location: address_for(origin, index)?,
                bytes: InstructionBytes::new(encoded.to_vec())
                    .expect("encoded SH-2 instructions are non-empty"),
                instruction: *instruction,
            });
            bytes.extend_from_slice(&encoded);
        }

        let decoded = verify_placed_program(&bytes, origin).map_err(AssemblerError::Verify)?;
        for (index, (expected, actual)) in instructions.iter().zip(&decoded).enumerate() {
            if expected != actual {
                return Err(AssemblerError::SemanticRoundTripMismatch {
                    address: address_for(origin, index)?,
                    expected: *expected,
                    actual: *actual,
                });
            }
        }

        resolved_labels.sort_by(|left, right| left.name.cmp(&right.name));
        for span in &instruction_spans {
            let point = span.location;
            let flow = crate::Sh2::semantics(&span.instruction, &point)
                .map_err(AssemblerError::Semantics)?
                .control_flow;
            let (target, kind) = match flow.action {
                typed_isa_core::ControlAction::Transfer {
                    target: typed_isa_core::ControlTarget::Direct(target),
                } => (target, typed_isa_core::DirectControlKind::Transfer),
                typed_isa_core::ControlAction::LinkedTransfer {
                    target: typed_isa_core::ControlTarget::Direct(target),
                    ..
                } => (target, typed_isa_core::DirectControlKind::LinkedTransfer),
                _ => continue,
            };
            let target_location = target;
            let site = typed_isa_core::LocalControlSite {
                offset: span.offset,
                source: span.location,
                target: target_location,
                kind,
            };
            let target_offset = target_location
                .checked_sub(origin)
                .map(|offset| offset as usize);
            let _destination = typed_isa_core::validate_local_control_target::<_, _, ()>(
                &instruction_spans,
                &resolved_labels,
                bytes.len(),
                target_offset,
                site,
            )
            .map_err(|error| AssemblerError::LocalControl(Box::new(error)))?;
        }
        Ok(AssembledProgram {
            resolved_labels,
            origin,
            bytes,
            words,
            instructions,
            instruction_spans,
        })
    }

    fn collect_labels(&self, origin: u32) -> Result<BTreeMap<String, u32>, AssemblerError> {
        let mut labels = BTreeMap::new();
        let mut instruction_index = 0usize;
        for node in &self.nodes {
            if let Node::Label(label) = node {
                let address = address_for(origin, instruction_index)?;
                if labels.insert(label.clone(), address).is_some() {
                    return Err(AssemblerError::DuplicateLabel {
                        label: label.clone(),
                    });
                }
            } else {
                instruction_index =
                    instruction_index
                        .checked_add(1)
                        .ok_or(AssemblerError::AddressOverflow {
                            origin,
                            instruction_index,
                        })?;
            }
        }
        address_for(origin, instruction_index)?;
        Ok(labels)
    }
}

fn address_for(origin: u32, instruction_index: usize) -> Result<u32, AssemblerError> {
    let offset = u32::try_from(instruction_index)
        .ok()
        .and_then(|index| index.checked_mul(2))
        .ok_or(AssemblerError::AddressOverflow {
            origin,
            instruction_index,
        })?;
    origin
        .checked_add(offset)
        .ok_or(AssemblerError::AddressOverflow {
            origin,
            instruction_index,
        })
}

#[derive(Debug, Clone)]
enum Node {
    Label(String),
    Instruction(Instruction),
    Branch { branch: LabelBranch, label: String },
}

#[derive(Debug, Clone, Copy)]
enum LabelBranch {
    Bt,
    Bf,
    Bts,
    Bfs,
    Bra,
    Bsr,
}

impl LabelBranch {
    fn resolve(self, address: u32, target: u32) -> Result<Instruction, AssemblerError> {
        if target & 1 != 0 {
            return Err(AssemblerError::UnalignedBranchTarget { address, target });
        }
        let base = address
            .checked_add(4)
            .ok_or(AssemblerError::AddressOverflow {
                origin: address,
                instruction_index: 2,
            })?;
        let byte_delta = i64::from(target) - i64::from(base);
        debug_assert_eq!(byte_delta & 1, 0);
        let displacement = byte_delta / 2;
        match self {
            Self::Bt | Self::Bf | Self::Bts | Self::Bfs => {
                let disp =
                    i8::try_from(displacement).map_err(|_| AssemblerError::BranchOutOfRange {
                        address,
                        target,
                        bits: 8,
                    })?;
                Ok(match self {
                    Self::Bt => Instruction::Bt { disp },
                    Self::Bf => Instruction::Bf { disp },
                    Self::Bts => Instruction::Bts { disp },
                    Self::Bfs => Instruction::Bfs { disp },
                    _ => unreachable!(),
                })
            }
            Self::Bra | Self::Bsr => {
                if !(-2048..=2047).contains(&displacement) {
                    return Err(AssemblerError::BranchOutOfRange {
                        address,
                        target,
                        bits: 12,
                    });
                }
                let disp = displacement as i16;
                Ok(match self {
                    Self::Bra => Instruction::Bra { disp },
                    Self::Bsr => Instruction::Bsr { disp },
                    _ => unreachable!(),
                })
            }
        }
    }
}

/// Immutable placed program with semantic instructions and encoded forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssembledProgram {
    resolved_labels: Vec<typed_isa_core::ResolvedLabel<crate::CodeLocation>>,
    origin: u32,
    bytes: Vec<u8>,
    words: Vec<u16>,
    instructions: Vec<Instruction>,
    instruction_spans: Vec<InstructionSpan>,
}

/// Workspace-wide instruction-placement evidence specialized for SH-2.
pub type InstructionSpan = typed_isa_core::InstructionSpan<crate::CodeLocation, Instruction>;

impl AssembledProgram {
    /// Borrow all user-defined labels in name order, including data and end labels.
    pub fn resolved_labels(&self) -> &[typed_isa_core::ResolvedLabel<crate::CodeLocation>] {
        &self.resolved_labels
    }

    /// Return the architectural location bound to a user-defined label.
    pub fn label_location(&self, name: &str) -> Option<crate::CodeLocation> {
        self.resolved_labels
            .binary_search_by(|binding| binding.name.as_str().cmp(name))
            .ok()
            .map(|index| self.resolved_labels[index].location)
    }

    /// Returns the requested program origin.
    pub fn origin(&self) -> crate::CodeLocation {
        self.origin
    }

    /// Returns the big-endian encoded bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Consumes the program and returns its bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Returns encoded instruction words in placement order.
    pub fn words(&self) -> &[u16] {
        &self.words
    }

    /// Returns semantic instructions in placement order.
    pub fn instructions(&self) -> &[Instruction] {
        &self.instructions
    }

    /// Returns the exact bytes, location, and typed identity of each instruction.
    pub fn instruction_spans(&self) -> &[InstructionSpan] {
        &self.instruction_spans
    }
}

/// Failure to resolve, place, encode, or verify an assembler program.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AssemblerError {
    /// A direct local transfer contradicts the assembled entry contract.
    #[error("{0}")]
    LocalControl(Box<typed_isa_core::LocalControlError<crate::CodeLocation, ()>>),
    /// Static control-flow derivation failed at an assembled instruction.
    #[error("{0}")]
    Semantics(crate::SemanticError),

    /// The requested origin is not two-byte aligned.
    #[error("SH-2 assembly origin 0x{origin:08X} is not two-byte aligned")]
    UnalignedOrigin {
        /// Rejected origin address.
        origin: u32,
    },
    /// A label name is declared more than once.
    #[error("duplicate label `{label}`")]
    DuplicateLabel {
        /// Duplicated label name.
        label: String,
    },
    /// A branch refers to an undeclared label.
    #[error("undefined label `{label}`")]
    UndefinedLabel {
        /// Missing label name.
        label: String,
    },
    /// The origin plus an instruction offset overflows 32 bits.
    #[error("SH-2 address overflow from 0x{origin:08X} at instruction {instruction_index}")]
    AddressOverflow {
        /// Program origin involved in the overflow.
        origin: u32,
        /// Zero-based instruction index involved in the overflow.
        instruction_index: usize,
    },
    /// A branch target is not two-byte aligned.
    #[error("branch at 0x{address:08X} has unaligned target 0x{target:08X}")]
    UnalignedBranchTarget {
        /// Address of the branch instruction.
        address: u32,
        /// Rejected target address.
        target: u32,
    },
    /// A branch target cannot be represented by the selected displacement field.
    #[error("{bits}-bit branch at 0x{address:08X} cannot reach 0x{target:08X}")]
    BranchOutOfRange {
        /// Address of the branch instruction.
        address: u32,
        /// Requested target address.
        target: u32,
        /// Width of the signed displacement field.
        bits: u8,
    },
    /// A delayed branch is the last instruction in the program.
    #[error("delayed branch at 0x{branch_address:08X} has no delay-slot instruction")]
    MissingDelaySlot {
        /// Address of the delayed branch.
        branch_address: u32,
    },
    /// An instruction forbidden by SH-2 occupies a delay slot.
    #[error(
        "instruction {instruction} at 0x{slot_address:08X} is illegal in the delay slot of 0x{branch_address:08X}"
    )]
    IllegalDelaySlot {
        /// Address of the delayed branch.
        branch_address: u32,
        /// Address of the invalid delay-slot instruction.
        slot_address: u32,
        /// Invalid delay-slot instruction.
        instruction: Instruction,
    },
    /// Encoding a semantic instruction failed.
    #[error(transparent)]
    Encode(EncodeError),
    /// Post-placement decode or byte verification failed.
    #[error(transparent)]
    Verify(VerifyError),
    /// Decoded semantics differ from the instructions supplied to the assembler.
    #[error(
        "SH-2 semantic round-trip mismatch at 0x{address:08X}: expected {expected}, got {actual}"
    )]
    SemanticRoundTripMismatch {
        /// Address of the mismatched instruction.
        address: u32,
        /// Instruction supplied to the assembler.
        expected: Instruction,
        /// Instruction decoded from assembled bytes.
        actual: Instruction,
    },
}
