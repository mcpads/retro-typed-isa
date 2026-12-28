//! DDI 0100I A4.1.12, .19, .32–33, .36–37, .96 and A5.5.
use super::*;
use arm7tdmi::{
    Coprocessor as Cp, CoprocessorOpcode as Op, CoprocessorRegister as Cr, IndexMode::*,
};

fn cr(word: u32, position: u32) -> Cr {
    Cr::new(nibble(word, position) as u8).unwrap()
}

pub(super) fn memory_or_pair(word: u32, condition: Option<Condition>) -> Option<B> {
    let (n, d) = (nibble(word, 16), nibble(word, 12));
    let coprocessor = Cp::new(nibble(word, 8) as u8).unwrap();
    let long = word & (1 << 22) != 0;
    let load = word & (1 << 20) != 0;
    let add = word & (1 << 23) != 0;
    let index = match (word & (1 << 24) != 0, word & (1 << 21) != 0) {
        (false, false) if add => CoprocessorUnindexed,
        // P=U=W=0 is extension space. Only MCRR/MRRC for v5TE.
        (false, false) if long && n != d && n != 15 && d != 15 => {
            return Some(B::CoprocessorDoubleRegisterTransfer {
                condition: condition?,
                load,
                coprocessor,
                opcode: Op::new(nibble(word, 4) as u8).unwrap(),
                first_arm_register: r(d),
                second_arm_register: r(n),
                coprocessor_register: cr(word, 0),
            });
        }
        (false, false) => return None,
        (true, false) => Offset,
        (_, true) if n == 15 => return None,
        (true, true) => PreIndexed,
        (false, true) => PostIndexed,
    };
    let register = cr(word, 12);
    let base = r(n);
    let offset_words = word as u8;
    Some(match condition {
        Some(condition) => Armv4T(A::CoprocessorDataTransfer {
            condition,
            load,
            long,
            coprocessor,
            register,
            base,
            offset_words,
            add,
            index,
        }),
        None => B::CoprocessorDataTransfer2 {
            load,
            long,
            coprocessor,
            register,
            base,
            offset_words,
            add,
            index,
        },
    })
}

pub(super) fn operation(word: u32, condition: Option<Condition>) -> Option<B> {
    let coprocessor = Cp::new(nibble(word, 8) as u8).unwrap();
    let (first, second) = (cr(word, 16), cr(word, 0));
    let info = (word >> 5 & 7) as u8;
    let code = nibble(word, 20) as u8;
    if word & 16 == 0 {
        let opcode = Op::new(code).unwrap();
        let destination = cr(word, 12);
        Some(match condition {
            Some(condition) => Armv4T(A::CoprocessorDataOperation {
                condition,
                coprocessor,
                opcode,
                info,
                destination,
                first,
                second,
            }),
            None => B::CoprocessorDataOperation2 {
                coprocessor,
                opcode,
                info,
                destination,
                first,
                second,
            },
        })
    } else {
        let opcode = code / 2;
        let load = code % 2 == 1;
        let d = nibble(word, 12);
        if !load && d == 15 {
            return None;
        }
        let arm_register = r(d);
        Some(match condition {
            Some(condition) => Armv4T(A::CoprocessorRegisterTransfer {
                condition,
                load,
                coprocessor,
                opcode,
                info,
                arm_register,
                first,
                second,
            }),
            None => B::CoprocessorRegisterTransfer2 {
                load,
                coprocessor,
                opcode,
                info,
                arm_register,
                first,
                second,
            },
        })
    }
}
