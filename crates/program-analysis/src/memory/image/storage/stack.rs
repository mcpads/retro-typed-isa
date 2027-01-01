//! Frame and call contracts share the same physical separation rule.
//! Use the same logical windows and physical pieces as image checks.
use super::{ByteSpan, Piece, StorageError, StorageWindow, Windows};

#[derive(Clone, Copy)]
enum Other<T> {
    Stack,
    Fixed(T),
    Protected(usize),
}

// Only a successful placement yields this index. Keep the checked map
// and exact pieces together for later accesses under that placement.
pub(crate) struct StackIndex<T> {
    map: Windows,
    fixed: Vec<(Piece, Other<T>)>,
    protected: Vec<(Piece, Other<T>)>,
}

// Both start and end must be monotone. Fixed pieces are disjoint.
// The protection index discards covered pieces to meet the same rule.
fn overlap<T: Copy>(targets: &[(Piece, T)], piece: Piece) -> Option<(u32, u32, T)> {
    let i = targets.partition_point(|(p, _)| p.end() < piece.start());
    let &(other, target) = targets.get(i)?;
    let (address, other) = piece.overlap(other)?;
    Some((address, other, target))
}

fn check<T: Copy, E: From<StorageError>>(
    windows: &[StorageWindow],
    fixed: impl Iterator<Item = (ByteSpan, T)>,
    reserved: impl Iterator<Item = ByteSpan>,
    protected: &[ByteSpan],
    alias: impl Fn(u32, u32, Other<T>) -> E,
) -> Result<StackIndex<T>, E> {
    use Other::{Fixed, Stack};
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

    let mut index = StackIndex {
        map,
        fixed: places,
        protected: Vec::new(),
    };
    index.protect(protected, alias)?;
    Ok(index)
}

impl<T: Copy> StackIndex<T> {
    // Other protected ranges may overlap fixed bytes and each other.
    // Only the stack must already be disjoint from those ranges.
    fn protect<E: From<StorageError>>(
        &mut self,
        protected: &[ByteSpan],
        alias: impl Fn(u32, u32, Other<T>) -> E,
    ) -> Result<(), E> {
        if protected.is_empty() {
            return Ok(());
        }
        let stack: Vec<_> = self
            .fixed
            .iter()
            .copied()
            .filter(|(_, owner)| matches!(owner, Other::Stack))
            .collect();
        for (i, &span) in protected.iter().enumerate() {
            for p in self.map.project(span).map_err(StorageError::Unmapped)? {
                if let Some((other, address, _)) = overlap(&stack, p) {
                    return Err(alias(address, other, Other::Protected(i)));
                }
                self.protected.push((p, Other::Protected(i)));
            }
        }
        self.protected.sort_by_key(|(p, _)| p.start());
        let mut end = None;
        self.protected.retain(|(p, _)| {
            if end.is_some_and(|last| p.end() <= last) {
                return false;
            }
            end = Some(p.end());
            true
        });
        Ok(())
    }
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

    fn target(conflict: Other<usize>) -> StackTarget {
        match conflict {
            Other::Fixed(i) => StackTarget::Code(i),
            Other::Protected(i) => StackTarget::Protected(i),
            Other::Stack => StackTarget::Stack,
        }
    }

    #[cfg(feature = "m68000-core")]
    impl StackIndex<usize> {
        pub(crate) fn data_conflict(
            &self,
            bytes: ByteSpan,
            write: bool,
        ) -> Result<Option<(u32, u32, StackTarget)>, u32> {
            for p in self.map.project(bytes)? {
                let hit = overlap(&self.fixed, p).or_else(|| {
                    if write {
                        overlap(&self.protected, p)
                    } else {
                        None
                    }
                });
                if let Some((at, other, owner)) = hit {
                    return Ok(Some((at, other, target(owner))));
                }
            }
            Ok(None)
        }
    }

    impl StackReservation {
        pub(crate) fn check_storage(
            self,
            windows: &[StorageWindow],
            code: &[ByteSpan],
            protected: &[ByteSpan],
        ) -> Result<StackIndex<usize>, StackError> {
            let instructions = code.iter().enumerate().map(|(i, &s)| (s, i));
            let reserved = self.private.into_iter().chain(self.incoming);
            check(
                windows,
                instructions,
                reserved,
                protected,
                |address, other, conflict| StackError::Alias {
                    address,
                    other,
                    target: target(conflict),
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
    use super::*;
    use crate::calls::{
        aliases::{AliasError, StoreSpan},
        storage::{PlacementError, StackPlacement, StackTarget},
    };

    fn target(owner: Other<StackTarget>) -> StackTarget {
        match owner {
            Other::Fixed(t) => t,
            Other::Protected(i) => StackTarget::Protected(i),
            Other::Stack => StackTarget::Stack,
        }
    }

    impl StackIndex<StackTarget> {
        pub(crate) fn check_stores(&self, stores: &[StoreSpan]) -> Result<(), AliasError> {
            for &StoreSpan {
                entry,
                site,
                bytes,
                word,
            } in stores
            {
                let parts = self
                    .map
                    .project(bytes)
                    .map_err(|address| AliasError::Unmapped {
                        entry,
                        site,
                        address,
                    })?;
                for piece in parts {
                    let hit = overlap(&self.fixed, piece)
                        .filter(|&(address, other, target)| {
                            !matches!(target, Other::Fixed(StackTarget::Word(w))
                                if word == Some(w) && Some(bytes) == ByteSpan::new(w, 4)
                                    && address == other)
                        })
                        .or_else(|| overlap(&self.protected, piece));
                    if let Some((address, other, owner)) = hit {
                        return Err(AliasError::Alias {
                            entry,
                            site,
                            address,
                            other,
                            target: target(owner),
                        });
                    }
                }
            }
            Ok(())
        }
    }

    impl StackPlacement<'_> {
        pub(crate) fn check_storage(
            &self,
            fixed: &[(ByteSpan, StackTarget)],
            reserved: impl Iterator<Item = ByteSpan>,
        ) -> Result<StackIndex<StackTarget>, PlacementError> {
            check(
                self.windows,
                fixed.iter().copied(),
                reserved,
                self.protected,
                |address, other, conflict| {
                    let target = target(conflict);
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
