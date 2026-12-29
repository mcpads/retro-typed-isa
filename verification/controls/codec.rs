//! Exercise the ordinary identity comparison with a real pair of manual
//! fixtures. The encoder and decoder can disagree separately or together.
use crate::pair::{self, Difference};
use std::{any::Any, cell::RefCell, collections::BTreeSet};
use typed_isa_core::{DecodedInstruction, InstructionBytes, TypedIsa};

struct Selection<P, I> {
    pc: P,
    wires: [&'static [u8]; 2],
    instructions: [Option<I>; 2],
}

// The fixture visits many profiles and PCs. Collect only the requested
// inputs. Each control owns its test thread, with no shared mutable codec.
thread_local! {
    static CAPTURE: RefCell<Option<(&'static str, Box<dyn Any>)>> = const { RefCell::new(None) };
}

#[track_caller]
pub(crate) fn check<P: TypedIsa>(pc: P::CodeLocation, bytes: &[u8], expected: P::Instruction)
where
    P::CodeLocation: 'static,
    P::Instruction: 'static,
{
    CAPTURE.with_borrow_mut(|slot| {
        let Some((profile, selected)) = slot else {
            return;
        };
        if *profile != P::PROFILE_ID {
            return;
        }
        let rows = selected
            .downcast_mut::<Selection<P::CodeLocation, P::Instruction>>()
            .unwrap();
        if pc == rows.pc
            && let Some(i) = rows.wires.iter().position(|&wire| bytes == wire)
        {
            if let Some(old) = &rows.instructions[i] {
                assert_eq!(old, &expected);
            } else {
                rows.instructions[i] = Some(expected.clone());
            }
        }
    });
    pair::check::<P>(pc, bytes, expected);
}

#[derive(Default)]
pub(crate) struct Controls(BTreeSet<&'static str>);

impl Controls {
    #[track_caller]
    pub(crate) fn finished<const N: usize>(self, expected: [&str; N]) {
        assert_eq!(self.0.len(), N);
        assert_eq!(self.0, BTreeSet::from(expected));
    }

    #[track_caller]
    pub(crate) fn challenge<P: TypedIsa>(
        &mut self,
        fixture: fn(),
        pc: P::CodeLocation,
        wires: [&'static [u8]; 2],
    ) -> [P::Instruction; 2]
    where
        P::CodeLocation: 'static,
        P::Instruction: 'static,
    {
        assert!(
            self.0.insert(P::PROFILE_ID),
            "duplicate profile {}",
            P::PROFILE_ID
        );
        assert_eq!(wires[0].len(), wires[1].len());
        assert_ne!(wires[0], wires[1]);
        let selection = Selection::<_, P::Instruction> {
            pc: pc.clone(),
            wires,
            instructions: [None, None],
        };
        assert!(
            CAPTURE
                .replace(Some((P::PROFILE_ID, Box::new(selection))))
                .is_none()
        );
        fixture();
        let (_, selected) = CAPTURE.take().unwrap();
        let rows = selected
            .downcast::<Selection<P::CodeLocation, P::Instruction>>()
            .unwrap();
        let [Some(a), Some(b)] = rows.instructions else {
            panic!(
                "{} fixture did not visit both {wires:02x?} at {pc:?}",
                P::PROFILE_ID
            );
        };
        assert_ne!(a, b);
        let meanings = [a, b];

        // Transpose raw encodings only. Keep the consumed source of the
        // faulty decoder exact, so that checking length or spelling cannot
        // detect a wrong instruction.
        let other = |raw: &[u8]| {
            if raw == wires[0] {
                wires[1]
            } else {
                assert_eq!(raw, wires[1]);
                wires[0]
            }
        };
        let encode = |ins: &P::Instruction| {
            let ordinary = P::encode_one(ins, &pc).unwrap();
            InstructionBytes::new(other(ordinary.as_slice())).unwrap()
        };
        let decode = |raw: &[u8]| {
            let swapped = P::decode_one(other(raw), &pc).unwrap();
            assert_eq!(swapped.source().as_slice(), other(raw));
            DecodedInstruction::new(
                swapped.into_instruction(),
                InstructionBytes::new(raw).unwrap(),
            )
        };
        for (i, original) in meanings.iter().enumerate() {
            let raw = wires[i];
            let enc = P::encode_one(original, &pc).unwrap();
            let dec = P::decode_one(raw, &pc).unwrap();
            let wrong_enc = encode(original);
            let wrong_dec = decode(raw);
            assert_eq!(wrong_enc.as_slice(), wires[1 - i]);
            assert_eq!(wrong_dec.instruction(), &meanings[1 - i]);
            assert_eq!(wrong_dec.source().as_slice(), raw);

            // Both classic round trips pass when the two mistakes cancel.
            assert_eq!(encode(wrong_dec.instruction()).as_slice(), raw);
            assert_eq!(decode(wrong_enc.as_slice()).instruction(), original);
            let compare = |e, d| pair::compare(raw, original, Some(e), Some(d));
            assert_eq!(compare(&enc, &dec), Ok(()));
            assert_eq!(compare(&wrong_enc, &dec), Err(Difference::Encoding));
            assert_eq!(compare(&enc, &wrong_dec), Err(Difference::Decoding));
            assert_eq!(compare(&wrong_enc, &wrong_dec), Err(Difference::Both));

            // The right instruction with a wrong consumed source must also fail.
            let wrong_source = DecodedInstruction::new(original.clone(), wrong_enc.clone());
            assert_eq!(compare(&enc, &wrong_source), Err(Difference::Decoding));
        }
        meanings
    }
}
