//! A locally checked routine binds its own instructions. Linking preserves
//! input order so all checks report the same flattened inventory indices.
use crate::{
    ByteSpan,
    memory::{ImagePart, OutputError, image::output::Checker},
};
use std::cell::OnceCell;
use typed_isa_core::InstructionBytes;

#[derive(Debug)]
pub(super) struct Code {
    pub(super) spans: Vec<ByteSpan>,
    // The first alias blocks installation without changing stack analysis.
    bytes: Result<Vec<u8>, usize>,
}

impl Code {
    pub(super) fn local(
        spans: Vec<ByteSpan>,
        encodings: Vec<OnceCell<Option<InstructionBytes>>>,
    ) -> Self {
        let mut bytes = Vec::new();
        for (i, encoding) in encodings.into_iter().enumerate() {
            let span = spans[i];
            let Some(data) = encoding
                .into_inner()
                .flatten()
                .filter(|b| b.len().get() as u64 == u64::from(span.last() - span.first()) + 1)
            else {
                return Self {
                    spans,
                    bytes: Err(i),
                };
            };
            bytes.extend_from_slice(data.as_slice());
        }
        Self {
            spans,
            bytes: Ok(bytes),
        }
    }

    pub(super) fn linked<'a>(bodies: impl Iterator<Item = &'a Self>) -> Self {
        let mut spans = Vec::new();
        let mut bytes = Ok(Vec::new());
        for body in bodies {
            if let Ok(out) = &mut bytes {
                match &body.bytes {
                    Ok(data) => out.extend_from_slice(data),
                    Err(i) => bytes = Err(spans.len() + i),
                }
            }
            spans.extend_from_slice(&body.spans);
        }
        Self { spans, bytes }
    }

    pub(super) fn check_output(
        &self,
        output: &[u8],
        offset: impl Fn(u32) -> Option<usize>,
    ) -> Result<(), OutputError> {
        if self.spans.is_empty() {
            return Err(OutputError::Empty);
        }
        let mut checker = Checker::new(output, offset);
        let mut bytes = self
            .bytes
            .as_ref()
            .map_err(|&i| OutputError::Decode(i))?
            .iter();
        for (i, span) in self.spans.iter().enumerate() {
            for address in span.first()..=span.last() {
                let &value = bytes.next().ok_or(OutputError::Decode(i))?;
                checker.byte(ImagePart::Instruction(i), address, value)?;
            }
        }
        if bytes.next().is_some() {
            return Err(OutputError::Decode(self.spans.len() - 1));
        }
        Ok(())
    }
}
