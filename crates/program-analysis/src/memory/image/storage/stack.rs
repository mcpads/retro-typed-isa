//! A stack and the entire certified code inventory must fit together.
//! Use the same disjoint logical windows and physical pieces as image checks.
use super::{ByteSpan, StorageError, StorageWindow, Windows};
use crate::frames::{StackError, StackReservation, StackTarget};

impl StackReservation {
    pub(crate) fn check_storage(
        self,
        windows: &[StorageWindow],
        code: &[ByteSpan],
        protected: &[ByteSpan],
    ) -> Result<(), StackError> {
        use StackTarget::{Code, Protected, Stack};
        let map = Windows::new(windows)?;
        let mut places = Vec::with_capacity(code.len());
        let instructions = code.iter().enumerate().map(|(i, &s)| (s, Code(i)));
        let reserved = [self.private, self.incoming]
            .into_iter()
            .flatten()
            .map(|s| (s, Stack));
        for (span, owner) in instructions.chain(reserved) {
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
                    (Stack, target) => StackError::Alias {
                        address: first,
                        other: second,
                        target,
                    },
                    (target, Stack) => StackError::Alias {
                        address: second,
                        other: first,
                        target,
                    },
                    _ => StorageError::Overlap { first, second }.into(),
                });
            }
        }

        // Protected regions can overlap each other or code. The stack
        // pieces are now disjoint, so their ends are also sorted.
        places.retain(|&(_, owner)| owner == Stack);
        for (i, &span) in protected.iter().enumerate() {
            for p in map.project(span).map_err(StorageError::Unmapped)? {
                let j = places.partition_point(|(s, _)| s.end() < p.start());
                if let Some((s, _)) = places.get(j)
                    && let Some((address, other)) = s.overlap(p)
                {
                    return Err(StackError::Alias {
                        address,
                        other,
                        target: Protected(i),
                    });
                }
            }
        }
        Ok(())
    }
}
