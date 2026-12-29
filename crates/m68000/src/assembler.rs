mod layout;
#[cfg(kani)]
mod proofs;

use layout::Layout;
use typed_isa_core::StaticSemantics;

use thiserror::Error;
use typed_isa_core::InstructionBytes;

use crate::{
    BranchKind, CodeLocation, Condition, DataRegister, DecodeError, EncodeError, Instruction,
    decode_bytes, encode_bytes,
};

/// Workspace-wide instruction-placement evidence specialized for MC68000.
pub type InstructionSpan = typed_isa_core::InstructionSpan<CodeLocation, Instruction>;

/// Compatibility name for an MC68000 instruction span.
pub type PlacedInstruction = InstructionSpan;

/// Displacement policy for one symbolic `BRA`, `BSR` or `Bcc`.
///
/// See [M68000PRM](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf)
/// pp. 4-25–26, 4-55 and 4-59–60. Both forms use the opcode address plus two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchSize {
    /// Require a nonzero signed byte displacement. The instruction occupies two bytes.
    Byte,
    /// Require a signed word displacement. The instruction occupies four bytes.
    Word,
    /// Start with a byte and widen to a word only when required for the symbolic
    /// branches to fit. See [`Assembler::branch`] for restrictions on the unit.
    Auto,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// A verified MC68000 program and its per-instruction placements.
pub struct AssembledProgram {
    resolved_labels: Vec<typed_isa_core::ResolvedLabel<crate::CodeLocation>>,
    /// The first output code location.
    pub origin: CodeLocation,
    /// The exact canonical big-endian instruction bytes.
    pub bytes: Vec<u8>,
    /// The verified instruction placements.
    pub instructions: Vec<PlacedInstruction>,
}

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

    /// Returns the first output code location.
    pub const fn origin(&self) -> CodeLocation {
        self.origin
    }

    /// Borrows the complete program bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Consumes the program and returns its complete byte stream.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Returns the verified instruction placements.
    pub fn instructions(&self) -> &[PlacedInstruction] {
        &self.instructions
    }

    /// Returns the exact bytes, location, and typed identity of each instruction.
    pub fn instruction_spans(&self) -> &[InstructionSpan] {
        &self.instructions
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
/// Failure returned while resolving, encoding, or verifying an assembly unit.
pub enum AssemblerError {
    /// A direct local transfer contradicts the assembled entry contract.
    #[error("{0}")]
    LocalControl(Box<typed_isa_core::LocalControlError<crate::CodeLocation, ()>>),
    /// Static control-flow derivation failed at an assembled instruction.
    #[error("{0}")]
    Semantics(crate::SemanticError),

    #[error("MC68000 program origin 0x{origin:08X} is not word-aligned")]
    /// The program origin is not word-aligned.
    UnalignedOrigin {
        /// The rejected origin.
        origin: u32,
    },
    #[error("duplicate label {label:?}")]
    /// A label name was declared more than once.
    DuplicateLabel {
        /// The duplicate label.
        label: String,
    },
    #[error("undefined label {label:?}")]
    /// A symbolic branch references an undeclared label.
    UndefinedLabel {
        /// The missing label.
        label: String,
    },
    /// The requested byte displacement is zero or outside the signed byte range.
    #[error(
        "branch at 0x{address:08X} cannot reach 0x{target:08X} with a nonzero signed byte displacement"
    )]
    ByteBranchOutOfRange {
        /// The branch instruction address.
        address: u32,
        /// The requested target address.
        target: u32,
    },
    /// Automatic sizing would leave a numeric PC-relative operand without a label.
    #[error("numeric PC-relative operand at node {node_index} in an automatically sized unit")]
    UntrackedPcRelative {
        /// The offending instruction's source index, counting labels.
        node_index: usize,
    },
    /// The emitted stream gave a symbolic branch the wrong direct target.
    #[error("symbolic transfer at 0x{address:08X} expected 0x{expected:08X}, found {actual:?}")]
    SymbolicTargetMismatch {
        /// The branch instruction address.
        address: u32,
        /// The final logical address of the declared label.
        expected: u32,
        /// The decoded direct destination, if one was found.
        actual: Option<u32>,
    },
    #[error(
        "branch at 0x{address:08X} cannot reach 0x{target:08X} with a signed 16-bit displacement"
    )]
    /// A symbolic branch target does not fit a signed word displacement.
    BranchOutOfRange {
        /// The branch instruction address.
        address: u32,
        /// The requested target address.
        target: u32,
    },
    #[error("address overflow from 0x{origin:08X} at node {node_index}")]
    /// Program placement exceeds the 32-bit address space.
    AddressOverflow {
        /// The assembly origin.
        origin: u32,
        /// The node being placed when overflow occurred.
        node_index: usize,
    },
    /// The output would use a 24-bit instruction bus address twice.
    #[error("MC68000 program from 0x{origin:08X} exceeds the 24-bit bus at node {node_index}")]
    BusAddressReuse {
        /// The assembly origin.
        origin: u32,
        /// The first node that overlaps earlier bytes.
        node_index: usize,
    },
    #[error(transparent)]
    /// A typed instruction could not be encoded.
    Encode(#[from] EncodeError),
    #[error("decode failed at 0x{address:08X}: {source}")]
    /// Verification could not decode an instruction from the emitted stream.
    Decode {
        /// The absolute instruction address.
        address: u32,
        #[source]
        /// The underlying decode failure.
        source: DecodeError,
    },
    /// Decoding changed the number of instructions in the assembly unit.
    #[error("expected {expected} instructions, decoded {actual}")]
    InstructionCountMismatch {
        /// Number of instructions submitted to the encoder.
        expected: usize,
        /// Number of instructions recovered from the bytes.
        actual: usize,
    },
    #[error(
        "semantic byte round trip changed instruction at 0x{address:08X}: expected {expected:?}, decoded {actual:?}"
    )]
    /// Emitted bytes decoded to a different typed instruction.
    SemanticRoundTripMismatch {
        /// The absolute instruction address.
        address: u32,
        /// The instruction submitted to the assembler.
        expected: Instruction,
        /// The instruction recovered from emitted bytes.
        actual: Instruction,
    },
    #[error("instruction at 0x{address:08X} is not canonically encoded")]
    /// Input bytes decode but are not the canonical lowering of that typed instruction.
    NonCanonicalEncoding {
        /// The absolute instruction address.
        address: u32,
        /// The canonical encoding.
        canonical: Vec<u8>,
        /// The instruction recovered from emitted bytes.
        actual: Vec<u8>,
    },
}

#[derive(Debug, Clone, Default)]
/// A checked MC68000 assembler with symbolic branches.
pub struct Assembler {
    nodes: Vec<Node>,
}

impl Assembler {
    /// Creates an empty assembly unit.
    pub fn new() -> Self {
        Self::default()
    }

    /// Declares a label at the current output address.
    pub fn label(&mut self, name: impl Into<String>) -> &mut Self {
        self.nodes.push(Node::Label(name.into()));
        self
    }

    /// Appends an already-typed instruction.
    pub fn emit(&mut self, instruction: Instruction) -> &mut Self {
        self.nodes.push(Node::Instruction(instruction));
        self
    }

    /// Appends typed instructions in iteration order.
    pub fn emit_all(&mut self, instructions: impl IntoIterator<Item = Instruction>) -> &mut Self {
        self.nodes
            .extend(instructions.into_iter().map(Node::Instruction));
        self
    }

    /// Emit a word-displacement `BRA` to a label.
    pub fn bra(&mut self, label: impl Into<String>) -> &mut Self {
        self.branch(BranchKind::Always, BranchSize::Word, label)
    }

    /// Emit a word-displacement `BSR` to a label.
    pub fn bsr(&mut self, label: impl Into<String>) -> &mut Self {
        self.branch(BranchKind::Subroutine, BranchSize::Word, label)
    }

    /// Emit a word-displacement conditional branch to a label.
    pub fn bcc(&mut self, condition: Condition, label: impl Into<String>) -> &mut Self {
        self.branch(BranchKind::Conditional(condition), BranchSize::Word, label)
    }

    /// Emit a symbolic branch with an explicit displacement policy.
    ///
    /// Automatic sizing applies only to the selected branches. The other
    /// instruction widths are fixed, including [`Self::dbcc`]. The assembler
    /// recomputes all label displacements and checks each direct destination
    /// against the final label. If any branch uses [`BranchSize::Auto`], the
    /// unit must contain no emitted numeric PC-relative branches or effective
    /// addresses, including indexed forms.
    ///
    /// Absolute operands retain their literal addresses. Use labels for movable
    /// destinations and check external references after assembly. A `BSR`
    /// saves the new continuation, so consumers using its numeric value as data
    /// must verify that use separately. Sizing considers symbolic branch ranges
    /// only. All ordinary placement and local-control checks still apply.
    ///
    /// ```
    /// use m68000::{Assembler, BranchKind, BranchSize, CodeLocation, Instruction};
    /// let program = Assembler::new()
    ///     .branch(BranchKind::Always, BranchSize::Auto, "done")
    ///     .emit(Instruction::Nop)
    ///     .label("done")
    ///     .emit(Instruction::ReturnFromSubroutine)
    ///     .assemble(CodeLocation::new(0x1000))?;
    /// assert_eq!(program.bytes(), [0x60, 0x02, 0x4e, 0x71, 0x4e, 0x75]);
    /// # Ok::<(), m68000::AssemblerError>(())
    /// ```
    pub fn branch(
        &mut self,
        kind: BranchKind,
        size: BranchSize,
        label: impl Into<String>,
    ) -> &mut Self {
        self.nodes.push(Node::Branch {
            kind,
            size,
            label: label.into(),
        });
        self
    }

    /// Emit a `DBcc` to a label.
    pub fn dbcc(
        &mut self,
        condition: Condition,
        register: DataRegister,
        label: impl Into<String>,
    ) -> &mut Self {
        self.nodes.push(Node::DecrementBranch {
            condition,
            register,
            label: label.into(),
        });
        self
    }

    /// Resolves labels, encodes every instruction, and verifies the complete placed byte stream.
    pub fn assemble(&self, origin: CodeLocation) -> Result<AssembledProgram, AssemblerError> {
        let origin_address = origin.logical_address();
        if origin_address & 1 != 0 {
            return Err(AssemblerError::UnalignedOrigin {
                origin: origin_address,
            });
        }
        let mut resolved_labels = Vec::new();
        let layout = Layout::new(&self.nodes, origin_address)?;
        let mut bytes = Vec::new();
        let mut expected = Vec::new();
        let mut address = origin_address;
        for (node_index, node) in self.nodes.iter().enumerate() {
            let instruction = match node {
                Node::Label(label) => {
                    resolved_labels.push(typed_isa_core::ResolvedLabel {
                        name: label.clone(),
                        offset: bytes.len(),
                        location: CodeLocation::new(address),
                    });
                    continue;
                }
                Node::Instruction(instruction) => *instruction,
                Node::Branch { kind, label, .. } => Instruction::Branch {
                    kind: *kind,
                    displacement: layout.branch(node_index, address, label)?,
                },
                Node::DecrementBranch {
                    condition,
                    register,
                    label,
                } => Instruction::DecrementBranch {
                    condition: *condition,
                    register: *register,
                    displacement: layout.word(address, label)?,
                },
            };
            let encoded = encode_bytes(&instruction)?;
            expected.push((instruction, node.direct_label()));
            bytes.extend_from_slice(&encoded);
            address = add_length(origin_address, address, encoded.len(), node_index)?;
        }

        let instructions = verify_placed_program(&bytes, origin)?;
        if expected.len() != instructions.len() {
            return Err(AssemblerError::InstructionCountMismatch {
                expected: expected.len(),
                actual: instructions.len(),
            });
        }
        resolved_labels.sort_by(|left, right| left.name.cmp(&right.name));
        let program = AssembledProgram {
            resolved_labels,
            origin,
            bytes,
            instructions,
        };
        for ((instruction, label), span) in expected.into_iter().zip(&program.instructions) {
            if instruction != span.instruction {
                return Err(AssemblerError::SemanticRoundTripMismatch {
                    address: span.location.logical_address(),
                    expected: instruction,
                    actual: span.instruction,
                });
            }
            // This pass checks encoded direct targets only. Privileged
            // forms have no direct local transfer. Inspect the executable
            // path without assigning a runtime privilege to the program.
            let point = crate::AnalysisPoint::new(span.location, crate::PrivilegeMode::Supervisor);
            let flow = crate::Mc68000::semantics(&span.instruction, &point)
                .map_err(AssemblerError::Semantics)?
                .control_flow;
            let direct = flow.action.direct_transfer();
            if let Some(name) = label {
                let expected =
                    program
                        .label_location(name)
                        .ok_or_else(|| AssemblerError::UndefinedLabel {
                            label: name.to_owned(),
                        })?;
                let actual = direct.map(|(target, _)| target.location);
                if actual != Some(expected) {
                    return Err(AssemblerError::SymbolicTargetMismatch {
                        address: span.location.logical_address(),
                        expected: expected.logical_address(),
                        actual: actual.map(CodeLocation::logical_address),
                    });
                }
            }
            let Some((&target, kind)) = direct else {
                continue;
            };
            let target_location = target.location;
            // Resolve mirrors even across the 24-bit bus boundary. Prefer
            // an exact logical end label for a full address-space output.
            let delta = target_location
                .logical_address()
                .wrapping_sub(origin_address);
            let target_offset = if delta as usize <= program.bytes.len() {
                delta
            } else {
                crate::bus_address(delta)
            };
            if target_offset as usize > program.bytes.len() {
                continue;
            }
            // Label collection checked the whole output for overflow.
            let site = typed_isa_core::LocalControlSite {
                offset: span.offset,
                source: span.location,
                target: CodeLocation::new(origin_address + target_offset),
                kind,
            };
            let _destination = typed_isa_core::validate_local_control_target::<_, _, ()>(
                &program.instructions,
                &program.resolved_labels,
                program.bytes.len(),
                Some(target_offset as usize),
                site,
            )
            .map_err(|mut error| {
                error.site.target = target_location;
                AssemblerError::LocalControl(Box::new(error))
            })?;
        }
        Ok(program)
    }
}

#[derive(Debug, Clone)]
enum Node {
    Label(String),
    Instruction(Instruction),
    Branch {
        kind: BranchKind,
        size: BranchSize,
        label: String,
    },
    DecrementBranch {
        condition: Condition,
        register: DataRegister,
        label: String,
    },
}

impl Node {
    fn direct_label(&self) -> Option<&str> {
        match self {
            // DBT encodes its word but can never take that path.
            Self::DecrementBranch {
                condition: Condition::True,
                ..
            }
            | Self::Instruction(_)
            | Self::Label(_) => None,
            Self::Branch { label, .. } | Self::DecrementBranch { label, .. } => Some(label),
        }
    }
}

fn add_length(
    origin: u32,
    address: u32,
    byte_len: usize,
    node_index: usize,
) -> Result<u32, AssemblerError> {
    let byte_len = u32::try_from(byte_len)
        .map_err(|_| AssemblerError::AddressOverflow { origin, node_index })?;
    let end = address
        .checked_add(byte_len)
        .ok_or(AssemblerError::AddressOverflow { origin, node_index })?;
    if end - origin > crate::BUS_BYTES {
        return Err(AssemblerError::BusAddressReuse { origin, node_index });
    }
    Ok(end)
}

/// Decode and canonically re-encode an entire placed instruction stream.
pub fn verify_placed_program(
    bytes: &[u8],
    origin: CodeLocation,
) -> Result<Vec<PlacedInstruction>, AssemblerError> {
    let origin_address = origin.logical_address();
    if origin_address & 1 != 0 {
        return Err(AssemblerError::UnalignedOrigin {
            origin: origin_address,
        });
    }
    let mut placed = Vec::new();
    let mut offset = 0usize;
    while offset < bytes.len() {
        let offset_u32 = u32::try_from(offset).map_err(|_| AssemblerError::AddressOverflow {
            origin: origin_address,
            node_index: placed.len(),
        })?;
        let address =
            origin_address
                .checked_add(offset_u32)
                .ok_or(AssemblerError::AddressOverflow {
                    origin: origin_address,
                    node_index: placed.len(),
                })?;
        let decoded = decode_bytes(&bytes[offset..])
            .map_err(|source| AssemblerError::Decode { address, source })?;
        let encoded = encode_bytes(&decoded.instruction)?;
        let actual = &bytes[offset..offset + decoded.byte_len];
        if encoded != actual {
            return Err(AssemblerError::NonCanonicalEncoding {
                address,
                canonical: encoded,
                actual: actual.to_vec(),
            });
        }
        placed.push(PlacedInstruction {
            offset,
            location: CodeLocation::new(address),
            instruction: decoded.instruction,
            bytes: InstructionBytes::new(encoded)
                .expect("encoded MC68000 instructions are non-empty"),
        });
        offset += decoded.byte_len;
    }
    Ok(placed)
}

#[cfg(test)]
mod tests {
    use super::{AssemblerError, add_length};

    #[test]
    fn local_inventory_can_fill_but_not_reuse_the_bus() {
        let origin = 0x1270_0000;
        let end = origin + 0x0100_0000;
        assert_eq!(add_length(origin, end - 2, 2, 4).unwrap(), end);
        assert!(matches!(
            add_length(origin, end, 2, 5),
            Err(AssemblerError::BusAddressReuse {
                origin: 0x1270_0000,
                node_index: 5
            })
        ));
        assert!(matches!(
            add_length(0xffff_fffe, 0xffff_fffe, 2, 0),
            Err(AssemblerError::AddressOverflow { .. })
        ));
    }
}
