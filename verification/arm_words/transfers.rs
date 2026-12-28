//! Addressing modes 2–4, including their distinct P=0,W=1 rules.
use super::*;
use arm7tdmi::{
    AddressOffset, AddressingMode2, AddressingMode3,
    BlockAddressing::*,
    HalfwordOffset,
    HalfwordTransferKind::*,
    IndexMode::{self, *},
    RegisterList,
    TransferWidth::*,
};

fn index(word: u32) -> IndexMode {
    match (word & (1 << 24) != 0, word & (1 << 21) != 0) {
        (true, false) => Offset,
        (true, true) => PreIndexed,
        (false, false) => PostIndexed,
        (false, true) => PostIndexedUser,
    }
}

pub(super) fn single(word: u32, condition: Option<Condition>) -> Option<B> {
    let (n, d, m) = (nibble(word, 16), nibble(word, 12), nibble(word, 0));
    let index = index(word);
    let load = word & (1 << 20) != 0;
    let width = if word & (1 << 22) != 0 { Byte } else { Word };
    let offset = if word & (1 << 25) == 0 {
        AddressOffset::Immediate((word % 4096) as u16)
    } else {
        if word & 16 != 0 || m == 15 || (index != Offset && n == m) {
            return None;
        }
        AddressOffset::Register {
            register: r(m),
            shift: shift(word),
        }
    };
    let address = AddressingMode2 {
        base: r(n),
        offset,
        add: word & (1 << 23) != 0,
        index,
    };
    let Some(condition) = condition else {
        return (index == Offset && load && width == Byte && d == 15)
            .then_some(B::PreloadData { address });
    };
    if index != Offset && (n == 15 || n == d) {
        return None;
    }
    if d == 15 && (width == Byte || load && index == PostIndexedUser) {
        return None;
    }
    if n == 15 && d == 15 && load && matches!(offset,AddressOffset::Immediate(i) if i%4!=0) {
        return None;
    }
    Some(Armv4T(A::SingleTransfer {
        condition,
        load,
        width,
        register: r(d),
        address,
    }))
}

pub(super) fn extra(word: u32, condition: Condition) -> Option<B> {
    let (n, d, m) = (nibble(word, 16), nibble(word, 12), nibble(word, 0));
    let index = index(word);
    let write = index != Offset;
    if d == 15 || index == PostIndexedUser || (write && (n == 15 || n == d)) {
        return None;
    }
    let add = word & (1 << 23) != 0;
    let upper = nibble(word, 8);
    let mut literal = None;
    let offset = if word & (1 << 22) != 0 {
        let distance = upper * 16 + m;
        if n == 15 {
            let pc = PC + 8;
            literal = Some(if add { pc + distance } else { pc - distance });
        }
        HalfwordOffset::Immediate(distance as u8)
    } else {
        if upper != 0 || m == 15 || (write && m == n) {
            return None;
        }
        HalfwordOffset::Register(r(m))
    };
    let address = AddressingMode3 {
        base: r(n),
        offset,
        add,
        index,
    };
    let load = word & (1 << 20) != 0;
    let kind = match (word >> 5 & 3, load) {
        (1, _) => UnsignedHalfword,
        (2, true) => SignedByte,
        (3, true) => SignedHalfword,
        (op @ (2 | 3), false) => {
            let load = op == 2;
            if d % 2 != 0 || d >= 14 || (write && n == d + 1) || literal.is_some_and(|v| v % 8 != 0)
            {
                return None;
            }
            if load && matches!(offset, HalfwordOffset::Register(_)) && (d..=d + 1).contains(&m) {
                return None;
            }
            return Some(B::DoublewordTransfer {
                condition,
                load,
                first_register: r(d),
                address,
            });
        }
        _ => unreachable!(),
    };
    if kind != SignedByte && literal.is_some_and(|v| v % 2 != 0) {
        return None;
    }
    Some(Armv4T(A::HalfwordTransfer {
        condition,
        load,
        kind,
        register: r(d),
        address,
    }))
}

pub(super) fn block(word: u32, condition: Condition) -> Option<B> {
    let addressing = [
        DecrementAfter,
        IncrementAfter,
        DecrementBefore,
        IncrementBefore,
    ][(word >> 23 & 3) as usize];
    let (n, list) = (nibble(word, 16), word as u16);
    let load = word & (1 << 20) != 0;
    let write_back = word & (1 << 21) != 0;
    let user_registers = word & (1 << 22) != 0;
    if n == 15 || list == 0 {
        return None;
    }
    if write_back {
        if user_registers && !(load && list & 0x8000 != 0) {
            return None;
        }
        if list & (1 << n) != 0 && (load || list.trailing_zeros() != n) {
            return None;
        }
    }
    Some(Armv4T(A::BlockTransfer {
        condition,
        load,
        addressing,
        write_back,
        user_registers,
        base: r(n),
        registers: RegisterList::new(list).unwrap(),
    }))
}
