//! Observe public decisions for the four possible tails at offset 8.
//! Only a branch wider than one placement unit has an aligned interior.
use super::Rows;
use std::{collections::BTreeMap, fmt::Debug};
use typed_isa_core::{
    DirectControlKind, InstructionSpan, LocalControlError, LocalControlFailure, LocalControlSite,
    ResolvedLabel, TypedIsa,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tail {
    Code,
    Data,
    DefinedEnd,
    Outside,
    Operand,
}
use Tail::*;

pub(super) struct Layouts(BTreeMap<(usize, usize), Vec<u32>>);

impl Layouts {
    pub fn read(rows: &mut Rows) -> Self {
        let mut layouts = BTreeMap::new();
        for (width, unit) in [(2, 1), (3, 1), (5, 1), (4, 2), (2, 2), (4, 4)] {
            let fields = rows.expected("layout", &[width, unit]);
            assert_eq!(fields.len(), 4 + usize::from(width > unit));
            layouts.insert((width as usize, unit as usize), fields);
        }
        Self(layouts)
    }

    pub fn cases(&self, encoding: &Encoding, symbols: bool, data: bool) -> Vec<Case> {
        let mut result = Vec::new();
        for (kind, op) in [
            (DirectControlKind::Transfer, encoding.branch),
            (DirectControlKind::LinkedTransfer, encoding.call),
        ] {
            let width = op.target.len();
            let unit = encoding.filler.len();
            assert_eq!(!op.interior.is_empty(), unit < width);
            let verdicts = &self.0[&(width, unit)];
            for (tail, &verdict) in [Code, Data, DefinedEnd, Outside, Operand]
                .into_iter()
                .zip(verdicts)
            {
                if tail == Data && !data {
                    continue;
                }
                let insn = if tail == Operand {
                    op.interior
                } else {
                    op.target
                };
                assert_eq!(insn.len(), width);
                let mut bytes = insn.to_vec();
                let mut starts = vec![0];
                while bytes.len() < 8 {
                    starts.push(bytes.len());
                    bytes.extend_from_slice(encoding.filler);
                }
                assert_eq!(bytes.len(), 8);
                if tail == Code {
                    starts.push(8);
                    bytes.extend_from_slice(encoding.filler);
                }
                let case = Case {
                    tail,
                    kind,
                    target: if tail == Operand { unit } else { 8 },
                    width,
                    unit,
                    bytes,
                    starts,
                    symbolic: false,
                    verdict,
                };
                if symbols && case.named() {
                    result.push(Case {
                        symbolic: true,
                        ..case.clone()
                    });
                }
                result.push(case);
            }
        }
        result
    }
}

#[derive(Clone, Copy)]
pub(super) struct Op {
    pub target: &'static [u8],
    pub interior: &'static [u8],
}

#[derive(Clone, Copy)]
pub(super) struct Encoding {
    pub branch: Op,
    pub call: Op,
    pub filler: &'static [u8],
}

#[derive(Clone, Debug)]
pub(super) struct Case {
    pub tail: Tail,
    pub kind: DirectControlKind,
    pub symbolic: bool,
    target: usize,
    width: usize,
    unit: usize,
    bytes: Vec<u8>,
    starts: Vec<usize>,
    verdict: u32,
}

impl Case {
    pub fn named(&self) -> bool {
        matches!(self.tail, Code | Data | DefinedEnd)
    }

    pub fn instructions<P: TypedIsa>(
        &self,
        pc: fn(usize) -> P::CodeLocation,
    ) -> Vec<P::Instruction> {
        self.starts
            .iter()
            .skip(usize::from(self.symbolic))
            .map(|&start| {
                let n = if start == 0 { self.width } else { self.unit };
                let src = &self.bytes[start..start + n];
                let decoded = P::decode_one(src, &pc(start)).unwrap();
                assert_eq!(decoded.source().as_slice(), src);
                decoded.into_instruction()
            })
            .collect()
    }

    pub fn success<C: Debug + Eq, I>(
        &self,
        pc: fn(usize) -> C,
        bytes: &[u8],
        spans: &[InstructionSpan<C, I>],
        labels: &[ResolvedLabel<C>],
    ) {
        assert_eq!(
            self.verdict,
            if self.tail == Outside { 0 } else { 2 },
            "unexpected success {self:?}"
        );
        assert_eq!(bytes, self.bytes);
        assert_eq!(spans.len(), self.starts.len());
        for (s, &k) in spans.iter().zip(&self.starts) {
            assert_eq!(s.offset, k);
            assert_eq!(s.location, pc(k));
        }
        if self.named() {
            assert_eq!(
                labels,
                ["alias", "target"].map(|n| ResolvedLabel {
                    name: n.into(),
                    offset: 8,
                    location: pc(8)
                })
            );
        } else {
            assert!(labels.is_empty());
        }
    }

    pub fn failure<C: Debug + Eq, S>(&self, pc: fn(usize) -> C, error: &LocalControlError<C, S>) {
        assert_eq!(self.verdict, 1, "unexpected rejection {self:?}");
        assert!(matches!(error.failure, LocalControlFailure::NotInstruction));
        assert_eq!(
            error.site,
            LocalControlSite {
                offset: 0,
                source: pc(0),
                target: pc(self.target),
                kind: self.kind
            }
        );
        if self.named() {
            assert_eq!(error.labels, ["alias", "target"]);
        } else {
            assert!(error.labels.is_empty());
        }
    }
}
