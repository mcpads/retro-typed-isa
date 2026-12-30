//! Byte membership, independent of the production span split.
use super::*;

fn coverage((front, rest): Parts, first: u32, byte: u32, expected: bool) {
    let in_span = |s: ByteSpan, b| s.first() <= b && b <= s.last();
    assert!(in_span(front, first));
    assert!(rest.is_none_or(|s| !s.overlaps(front)));
    assert_eq!(
        in_span(front, byte) || rest.is_some_and(|s| in_span(s, byte)),
        expected
    );
}

#[kani::proof]
fn aligned_operand() {
    let shift: u32 = match kani::any::<u8>() {
        0 => 0,
        1 => 1,
        _ => 2,
    };
    let zero: bool = kani::any();
    let io: bool = kani::any();
    let base: Option<u32> = kani::any();
    let m = MemoryLocation {
        space: if io {
            AddressSpace::Io
        } else {
            AddressSpace::Memory
        },
        base: if zero { Register::ZERO } else { Register::LINK },
        displacement: kani::any(),
        byte_len: 1 << shift,
    };
    let actual = scalar(m, |r| {
        assert_eq!(r, Register::LINK);
        base.ok_or(Error::Unresolved)
    });
    if io {
        assert_eq!(actual, Err(Error::Unsupported));
        return;
    }
    let Some(start) = (if zero { Some(0) } else { base }) else {
        assert_eq!(actual, Err(Error::Unresolved));
        return;
    };
    // In a widened sum, add one complete address space to handle a
    // negative displacement. The operand contains exactly the byte
    // addresses with the same natural unit number as the result.
    let ring = 1_i64 << 32;
    let address = ((ring + i64::from(start) + i64::from(m.displacement)) % ring) as u32;
    let byte: u32 = kani::any();
    let parts = actual.unwrap();
    assert!(parts.1.is_none());
    coverage(parts, address, byte, byte >> shift == address >> shift);
}

#[kani::proof]
fn search_words() {
    use BitStringOperation::{SearchOneDown, SearchZeroUp};
    let address: u32 = kani::any();
    let offset: u32 = kani::any();
    let length: u32 = kani::any();
    let down: bool = kani::any();
    let op = if down { SearchOneDown } else { SearchZeroUp };
    let actual = stream_words(op, BitStringMemory::Source, |r| match r.index() {
        30 => Ok(address),
        27 => Ok(offset),
        28 => Ok(length),
        _ => Err(Error::Unresolved),
    })
    .unwrap();
    if length == 0 {
        assert!(actual.is_none());
        return;
    }
    // Walk the ring in bits. For a word other than the initial word,
    // when would its nearest bit be visited if nothing matched?
    let byte: u32 = kani::any();
    let ring = 1_u64 << 35;
    let start = u64::from(address / 4) * 32 + u64::from(offset % 32);
    let target = u64::from(byte / 4) * 32;
    let distance = if down {
        (start + ring - (target + 31)) % ring
    } else {
        (target + ring - start) % ring
    };
    let needed = byte / 4 == address / 4 || distance < u64::from(length);
    coverage(actual.unwrap(), address, byte, needed);
}

#[kani::proof]
fn cache_image() {
    let command: u32 = kani::any();
    let write: bool = kani::any();
    let actual = cache(
        command,
        if write {
            AccessKind::Write
        } else {
            AccessKind::Read
        },
    );
    let control = command as u8;
    if control & 0xcc != 0 || control.count_ones() > 1 {
        assert_eq!(actual, Err(Error::Unsupported));
        return;
    }
    if control & (1 << if write { 4 } else { 5 }) == 0 {
        assert_eq!(actual, Ok(None));
        return;
    }
    // Fig. 7-2 occupies six consecutive 256-byte regions, from SA
    // through the region containing the last tag at SA+1532.
    let byte: u32 = kani::any();
    let ring = 1_u32 << 24;
    let region = (byte / 256 + ring - command / 256) % ring;
    coverage(actual.unwrap().unwrap(), command, byte, region < 6);
}
