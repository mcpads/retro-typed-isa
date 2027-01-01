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
    feature = "m68000-core",
    feature = "w65c816",
    feature = "z80-core"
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
    feature = "allegrex-core",
    feature = "psx-r3000a-core",
    feature = "sh2-core",
    feature = "sh4-core"
))]
mod calls {
    use super::super::Piece;
    use super::*;
    use crate::calls::{
        aliases::{AliasError, StoreSpan},
        storage::{PlacedStack, PlacementError, StackPlacement, StackTarget},
    };

    type Targets = Vec<(Piece, StackTarget)>;

    fn overlap(targets: &Targets, piece: Piece) -> Option<(u32, u32, StackTarget)> {
        let i = targets.partition_point(|(p, _)| p.end() < piece.start());
        let &(other, target) = targets.get(i)?;
        let (address, other) = piece.overlap(other)?;
        Some((address, other, target))
    }

    impl StackPlacement<'_> {
        // The same placement has already passed check_storage, so fixed and
        // reserved pieces are disjoint. Extra regions may cover either set
        // and must also be checked for an authorized tracked-word store.
        pub(crate) fn check_stores(
            &self,
            fixed: &[(ByteSpan, StackTarget)],
            stack: &PlacedStack,
            stores: &[StoreSpan],
        ) -> Result<(), AliasError> {
            if stores.is_empty() {
                return Ok(());
            }
            let map = Windows::new(self.windows).map_err(PlacementError::from)?;
            let reserved = stack
                .private
                .into_iter()
                .chain(stack.arguments)
                .chain(stack.saves.iter().copied());
            let project = |bytes| {
                map.project(bytes)
                    .map_err(|a| PlacementError::Storage(StorageError::Unmapped(a)))
            };
            let mut targets = Targets::with_capacity(fixed.len());
            for (bytes, target) in fixed
                .iter()
                .copied()
                .chain(reserved.map(|b| (b, StackTarget::Stack)))
            {
                targets.extend(project(bytes)?.map(|p| (p, target)));
            }
            targets.sort_by_key(|(p, _)| p.start());

            let mut extra = Targets::new();
            for (i, &bytes) in self.protected.iter().enumerate() {
                extra.extend(project(bytes)?.map(|p| (p, StackTarget::Protected(i))));
            }
            // Discard nested pieces only in the extra index. This preserves
            // their union and makes ends monotone for the interval lookup.
            extra.sort_by_key(|(p, _)| p.start());
            let mut end = None;
            extra.retain(|(p, _)| {
                if end.is_some_and(|last| p.end() <= last) {
                    return false;
                }
                end = Some(p.end());
                true
            });

            for &StoreSpan {
                entry,
                site,
                bytes,
                word,
            } in stores
            {
                let parts = map.project(bytes).map_err(|address| AliasError::Unmapped {
                    entry,
                    site,
                    address,
                })?;
                for piece in parts {
                    let hit = overlap(&targets, piece)
                        .filter(|&(address, other, target)| {
                            !matches!(target, StackTarget::Word(w)
                                if word == Some(w) && Some(bytes) == ByteSpan::new(w, 4)
                                    && address == other)
                        })
                        .or_else(|| overlap(&extra, piece));
                    if let Some((address, other, target)) = hit {
                        return Err(AliasError::Alias {
                            entry,
                            site,
                            address,
                            other,
                            target,
                        });
                    }
                }
            }
            Ok(())
        }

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
