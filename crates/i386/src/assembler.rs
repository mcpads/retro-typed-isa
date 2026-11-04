use std::collections::BTreeMap;
use typed_isa_core::StaticSemantics;

use typed_isa_core::{InstructionBytes, InstructionSpan};

use crate::{
    CodeLocation, CodeMode, DecodeError, EncodeError, Instruction, decode_bytes, encode_bytes,
};

#[derive(Debug, Clone)]
enum Node {
    Label(String),
    Instruction(Instruction),
    Data(Vec<u8>),
}

/// Sequential assembler for one explicit 80386 code-segment mode.
///
/// Labels record placed addresses; typed instructions and declared data are
/// emitted in insertion order. Relative fixups are represented by instruction
/// operands rather than label nodes in this assembler.
#[derive(Debug, Clone)]
pub struct Assembler {
    code_mode: CodeMode,
    nodes: Vec<Node>,
}

impl Assembler {
    /// Creates an empty assembler for `code_mode`.
    pub const fn new(code_mode: CodeMode) -> Self {
        Self {
            code_mode,
            nodes: Vec::new(),
        }
    }

    /// Returns the assembler's fixed code-segment mode.
    pub const fn code_mode(&self) -> CodeMode {
        self.code_mode
    }

    /// Declares `name` at the current byte address.
    pub fn label(&mut self, name: impl Into<String>) -> &mut Self {
        self.nodes.push(Node::Label(name.into()));
        self
    }

    /// Appends a typed instruction.
    pub fn emit(&mut self, instruction: Instruction) -> &mut Self {
        self.nodes.push(Node::Instruction(instruction));
        self
    }

    /// Emits declared non-executable data without interpreting it as an instruction.
    pub fn data(&mut self, bytes: impl Into<Vec<u8>>) -> &mut Self {
        self.nodes.push(Node::Data(bytes.into()));
        self
    }

    /// Places and verifies the complete program at `origin`.
    ///
    /// Each instruction must use the assembler's code mode and decode back to
    /// the same typed value and exact byte sequence.
    pub fn assemble(&self, origin: CodeLocation) -> Result<AssembledProgram, AssemblerError> {
        let mut resolved_labels = Vec::new();
        let mut labels = BTreeMap::new();
        let mut bytes = Vec::new();
        let mut instruction_spans = Vec::new();

        for node in &self.nodes {
            match node {
                Node::Label(label) => {
                    let location = placed_location(origin, bytes.len())?;
                    resolved_labels.push(typed_isa_core::ResolvedLabel {
                        name: label.clone(),
                        offset: bytes.len(),
                        location,
                    });
                    if labels.insert(label.clone(), location).is_some() {
                        return Err(AssemblerError::DuplicateLabel {
                            label: label.clone(),
                        });
                    }
                }
                Node::Data(data) => bytes.extend_from_slice(data),
                Node::Instruction(instruction) => {
                    if instruction.code_mode() != self.code_mode {
                        return Err(AssemblerError::CodeModeMismatch {
                            assembler: self.code_mode,
                            instruction: instruction.code_mode(),
                        });
                    }
                    let location = placed_location(origin, bytes.len())?;
                    let encoded = encode_bytes(instruction)?;
                    let decoded = decode_bytes(&encoded, self.code_mode)?;
                    if decoded.instruction() != instruction || decoded.source_bytes() != encoded {
                        return Err(AssemblerError::VerificationFailed {
                            offset: bytes.len(),
                        });
                    }
                    let offset = bytes.len();
                    bytes.extend_from_slice(&encoded);
                    instruction_spans.push(InstructionSpan {
                        offset,
                        location,
                        bytes: InstructionBytes::new(encoded)
                            .expect("encoded Intel 80386 instructions are non-empty"),
                        instruction: instruction.clone(),
                    });
                }
            }
        }

        resolved_labels.sort_by(|left, right| left.name.cmp(&right.name));
        for span in &instruction_spans {
            // No SS descriptor is assumed: inspect both architectural stack sizes.
            // Only direct destinations are consumed; indirect returns remain external.
            for stack_size in [crate::AddressSize::Bits16, crate::AddressSize::Bits32] {
                let point = crate::AnalysisPoint::new(
                    span.location,
                    crate::InterruptState::Unknown,
                    stack_size,
                );
                let flow = match self.code_mode {
                    CodeMode::Code16 => crate::I386Code16::semantics(&span.instruction, &point),
                    CodeMode::Code32 => crate::I386Code32::semantics(&span.instruction, &point),
                }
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
                let target_location = target.location;
                let site = typed_isa_core::LocalControlSite {
                    offset: span.offset,
                    source: span.location,
                    target: target_location,
                    kind,
                };
                let target_offset = (target_location.selector() == origin.selector())
                    .then(|| target_location.offset().checked_sub(origin.offset()))
                    .flatten()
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
        }
        Ok(AssembledProgram {
            resolved_labels,
            origin,
            code_mode: self.code_mode,
            bytes,
            instruction_spans,
        })
    }
}

fn placed_location(origin: CodeLocation, offset: usize) -> Result<CodeLocation, AssemblerError> {
    let offset = u32::try_from(offset).map_err(|_| AssemblerError::LocationOverflow { origin })?;
    let placed_offset = origin
        .offset()
        .checked_add(offset)
        .ok_or(AssemblerError::LocationOverflow { origin })?;
    Ok(CodeLocation::new(origin.selector(), placed_offset))
}

/// Immutable bytes, labels, and typed instruction spans from assembly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssembledProgram {
    resolved_labels: Vec<typed_isa_core::ResolvedLabel<crate::CodeLocation>>,
    origin: CodeLocation,
    code_mode: CodeMode,
    bytes: Vec<u8>,
    instruction_spans: Vec<InstructionSpan<CodeLocation, Instruction>>,
}

impl AssembledProgram {
    /// Borrow all user-defined labels in name order, including data and end labels.
    pub fn resolved_labels(&self) -> &[typed_isa_core::ResolvedLabel<crate::CodeLocation>] {
        &self.resolved_labels
    }

    /// Returns the requested program origin.
    pub const fn origin(&self) -> CodeLocation {
        self.origin
    }

    /// Returns the code-segment mode used for every instruction.
    pub const fn code_mode(&self) -> CodeMode {
        self.code_mode
    }

    /// Returns the complete byte stream, including declared data.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Consumes the result and returns its byte stream.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Returns the resolved address of `name`, if declared.
    pub fn label_location(&self, name: &str) -> Option<CodeLocation> {
        self.resolved_labels
            .binary_search_by(|binding| binding.name.as_str().cmp(name))
            .ok()
            .map(|index| self.resolved_labels[index].location)
    }

    /// Returns spans for executable instructions only.
    pub fn instruction_spans(&self) -> &[InstructionSpan<CodeLocation, Instruction>] {
        &self.instruction_spans
    }
}

/// Failure to place or verify an assembler program.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AssemblerError {
    /// A direct local transfer contradicts the assembled entry contract.
    #[error("{0}")]
    LocalControl(Box<typed_isa_core::LocalControlError<crate::CodeLocation, ()>>),
    /// Static control-flow derivation failed at an assembled instruction.
    #[error("{0}")]
    Semantics(crate::SemanticError),

    /// A label name is declared more than once.
    #[error("duplicate label `{label}`")]
    DuplicateLabel {
        /// Duplicated label name.
        label: String,
    },
    /// The origin plus output length overflows the code-segment offset.
    #[error("Intel 80386 assembly from {origin:?} exceeds the code-segment offset space")]
    LocationOverflow {
        /// Program origin involved in the overflow.
        origin: CodeLocation,
    },
    /// An instruction was constructed for a different code-segment mode.
    #[error(
        "assembler code mode {assembler:?} does not match instruction code mode {instruction:?}"
    )]
    CodeModeMismatch {
        /// Mode selected for the assembler.
        assembler: CodeMode,
        /// Mode captured by the instruction.
        instruction: CodeMode,
    },
    /// Typed encoding failed.
    #[error(transparent)]
    Encode(#[from] EncodeError),
    /// Verification decoding failed.
    #[error(transparent)]
    Decode(#[from] DecodeError),
    /// Encoded bytes did not decode to the same typed instruction.
    #[error("Intel 80386 instruction verification failed at output offset {offset:#x}")]
    VerificationFailed {
        /// Byte offset of the mismatched instruction.
        offset: usize,
    },
}
