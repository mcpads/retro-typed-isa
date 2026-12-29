//! Frame and call contracts share the same physical separation rule.
//! Use the same logical windows and physical pieces as image checks.
use super::{ByteSpan, StorageError, StorageWindow, Windows};

#[derive(Clone, Copy)]
enum Other<T> {
    Stack,
    Fixed(T),
    Protected(usize),
}

fn check<T: Copy, E: From<StorageError>>(
    windows: &[StorageWindow],
    fixed: impl Iterator<Item = (ByteSpan, T)>,
    reserved: impl Iterator<Item = ByteSpan>,
    protected: &[ByteSpan],
    alias: impl Fn(u32, u32, Other<T>) -> E,
) -> Result<(), E> {
    use Other::{Fixed, Protected, Stack};
    let map = Windows::new(windows)?;
    let mut places = Vec::with_capacity(fixed.size_hint().0);
    let fixed = fixed.map(|(span, owner)| (span, Fixed(owner)));
    for (span, owner) in fixed.chain(reserved.map(|s| (s, Stack))) {
        let parts = map.project(span).map_err(StorageError::Unmapped)?;
        places.extend(parts.map(|p| (p, owner)));
    }

    // Sort by the first storage byte. If any two intervals overlap,
    // some adjacent pair also overlaps, including pieces of one span.
    places.sort_by_key(|(part, _)| part.start());
    for pair in places.windows(2) {
        let [(a, left), (b, right)] = [pair[0], pair[1]];
        if let Some((first, second)) = a.overlap(b) {
            return Err(match (left, right) {
                (Stack, target) => alias(first, second, target),
                (target, Stack) => alias(second, first, target),
                _ => StorageError::Overlap { first, second }.into(),
            });
        }
    }

    // Protected regions can overlap each other or fixed inventory. The
    // stack pieces are now disjoint, so their ends are also sorted.
    places.retain(|&(_, owner)| matches!(owner, Stack));
    for (i, &span) in protected.iter().enumerate() {
        for p in map.project(span).map_err(StorageError::Unmapped)? {
            let j = places.partition_point(|(s, _)| s.end() < p.start());
            if let Some((s, _)) = places.get(j)
                && let Some((address, other)) = s.overlap(p)
            {
                return Err(alias(address, other, Protected(i)));
            }
        }
    }
    Ok(())
}

#[cfg(any(
    feature = "arm7tdmi",
    feature = "m68000",
    feature = "w65c816",
    feature = "z80"
))]
mod frames {
    use super::*;
    use crate::frames::{StackError, StackReservation, StackTarget};

    impl StackReservation {
        pub(crate) fn check_storage(
            self,
            windows: &[StorageWindow],
            code: &[ByteSpan],
            protected: &[ByteSpan],
        ) -> Result<(), StackError> {
            let instructions = code.iter().enumerate().map(|(i, &s)| (s, i));
            let reserved = self.private.into_iter().chain(self.incoming);
            check(
                windows,
                instructions,
                reserved,
                protected,
                |address, other, conflict| {
                    let target = match conflict {
                        Other::Fixed(i) => StackTarget::Code(i),
                        Other::Protected(i) => StackTarget::Protected(i),
                        Other::Stack => StackTarget::Stack,
                    };
                    StackError::Alias {
                        address,
                        other,
                        target,
                    }
                },
            )
        }
    }
}

#[cfg(any(
    feature = "allegrex",
    feature = "psx-r3000a",
    feature = "sh2",
    feature = "sh4"
))]
mod calls {
    use super::*;
    use crate::calls::storage::{PlacementError, StackPlacement, StackTarget};

    impl StackPlacement<'_> {
        pub(crate) fn check_storage(
            &self,
            fixed: &[(ByteSpan, StackTarget)],
            reserved: impl Iterator<Item = ByteSpan>,
        ) -> Result<(), PlacementError> {
            check(
                self.windows,
                fixed.iter().copied(),
                reserved,
                self.protected,
                |address, other, conflict| {
                    let target = match conflict {
                        Other::Fixed(t) => t,
                        Other::Protected(i) => StackTarget::Protected(i),
                        Other::Stack => StackTarget::Stack,
                    };
                    PlacementError::Alias {
                        address,
                        other,
                        target,
                    }
                },
            )
        }
    }
}
