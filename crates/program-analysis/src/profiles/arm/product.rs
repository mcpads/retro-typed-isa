//! DDI 0100I A4.1.34, .40, .76, .87, .128, .129.
//! Every input, including both halves of an accumulator, is pre-write.
use arm7tdmi::{AnalysisPoint, ArmInstruction as A, Location, Register};

pub(crate) struct Product {
    low: (Register, u32),
    high: Option<(Register, u32)>,
}

impl Product {
    pub(crate) fn word(&self, at: &AnalysisPoint, dest: &Location) -> Option<u32> {
        [Some(self.low), self.high]
            .into_iter()
            .flatten()
            .find(|(r, _)| *dest == Location::Register(at.register_location(*r)))
            .map(|(_, word)| word)
    }

    pub(crate) fn negative_zero(&self) -> (bool, bool) {
        let top = self.high.unwrap_or(self.low).1;
        (top >> 31 != 0, top == 0 && self.low.1 == 0)
    }
}

pub(crate) fn product(op: &A, read: impl Fn(Register) -> Option<u32>) -> Option<Product> {
    match *op {
        A::Multiply {
            destination,
            multiplicand,
            multiplier,
            accumulate,
            addend,
            ..
        } => {
            let mut word = read(multiplicand)?.wrapping_mul(read(multiplier)?);
            if accumulate {
                word = word.wrapping_add(read(addend)?);
            }
            Some(Product {
                low: (destination, word),
                high: None,
            })
        }
        A::MultiplyLong {
            signed,
            accumulate,
            destination_low,
            destination_high,
            multiplicand,
            multiplier,
            ..
        } => {
            let a = read(multiplicand)?;
            let b = read(multiplier)?;
            let mut pair = if signed {
                (i64::from(a as i32) * i64::from(b as i32)) as u64
            } else {
                u64::from(a) * u64::from(b)
            };
            if accumulate {
                let old =
                    u64::from(read(destination_high)?) << 32 | u64::from(read(destination_low)?);
                pair = pair.wrapping_add(old);
            }
            Some(Product {
                low: (destination_low, pair as u32),
                high: Some((destination_high, (pair >> 32) as u32)),
            })
        }
        _ => None,
    }
}
