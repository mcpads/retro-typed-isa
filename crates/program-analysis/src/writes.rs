//! Exactly-once outputs of a checked path interval.
//!
//! Supply an independent list of disjoint destinations and required values.
//! A destination can be an address, a stack offset, or a field of an object
//! whose identity the caller has established. The caller must identify every
//! relevant store from instruction facts, prove its width and value, and
//! reject any unaccounted alias or intervening call effect.

#[cfg(kani)]
mod proofs;
#[cfg(feature = "sh2")]
mod word;
#[cfg(feature = "sh2")]
pub use word::{Sh2WordAddress, Sh2WordError, Sh2WordOp, Sh2WordStore};

/// Failure of a required store or exit check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error<K, V> {
    /// Each destination has exactly one requirement.
    #[error("duplicate output {0:#06X?}")]
    Duplicate(K),
    /// The destination is outside the declared outputs.
    #[error("unexpected write to {0:#06X?}")]
    Unexpected(K),
    /// At least one path already wrote the destination.
    #[error("possible repeated write to {0:#06X?}")]
    Repeated(K),
    /// The store did not provide the required value.
    #[error("write to {0:#06X?} expected {1:?}, found {2:?}")]
    Value(K, V, V),
    /// At least one arrival at a checked exit lacks a required write.
    #[error("missing required write to {0:#06X?}")]
    Missing(K),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Coverage {
    Never,
    Sometimes,
    Always,
}

/// A path state for a fixed, usually small set of required writes.
/// Fork by cloning, merge with [Self::join] and call [Self::complete]
/// at every handoff. Any error rejects the path.
///
/// ```
/// use program_analysis::writes::{Error, RequiredWrites};
///
/// let mut left = RequiredWrites::new(&[(0x04, 20)]).unwrap();
/// let mut right = left.clone();
/// left.record(0x04, 20).unwrap();
/// let mut joined = left.join(&right).unwrap();
/// assert_eq!(joined.complete(), Err(Error::Missing(0x04)));
/// assert_eq!(joined.record(0x04, 20), Err(Error::Repeated(0x04)));
///
/// right.record(0x04, 20).unwrap();
/// left.join(&right).unwrap().complete().unwrap();
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequiredWrites<'a, K, V> {
    outputs: &'a [(K, V)],
    coverage: Vec<Coverage>,
}

impl<'a, K: Copy + Eq, V: Copy + Eq> RequiredWrites<'a, K, V> {
    /// Begin with no writes. Output order has no effect on store order.
    pub fn new(outputs: &'a [(K, V)]) -> Result<Self, Error<K, V>> {
        for (i, &(key, _)) in outputs.iter().enumerate() {
            if outputs[..i].iter().any(|&(k, _)| k == key) {
                return Err(Error::Duplicate(key));
            }
        }
        Ok(Self {
            outputs,
            coverage: vec![Coverage::Never; outputs.len()],
        })
    }

    /// Whether this exact destination has a requirement. Disjointness
    /// of other addresses and partial stores needs a separate check.
    pub fn contains(&self, key: K) -> bool {
        self.outputs.iter().any(|&(k, _)| k == key)
    }

    /// True if no arrival has written any of the required outputs.
    pub fn is_untouched(&self) -> bool {
        self.coverage.iter().all(|&c| c == Coverage::Never)
    }

    /// Check one whole, unconditional write on the current path.
    /// A write to an undeclared key is [Error::Unexpected]. For a declared
    /// key, a possible earlier write yields [Error::Repeated] even when
    /// the new value also differs. A rejected write leaves the state intact.
    pub fn record(&mut self, key: K, value: V) -> Result<(), Error<K, V>> {
        let i = self
            .outputs
            .iter()
            .position(|&(k, _)| k == key)
            .ok_or(Error::Unexpected(key))?;
        if self.coverage[i] != Coverage::Never {
            return Err(Error::Repeated(key));
        }
        let expected = self.outputs[i].1;
        if value != expected {
            return Err(Error::Value(key, expected, value));
        }
        self.coverage[i] = Coverage::Always;
        Ok(())
    }

    /// Merge arrivals sharing the same declarations. A possible write
    /// prevents another write, but cannot prove completion.
    pub fn join(&self, other: &Self) -> Option<Self> {
        if self.outputs != other.outputs {
            return None;
        }
        let mut merged = self.clone();
        for (a, b) in merged.coverage.iter_mut().zip(&other.coverage) {
            if a != b {
                *a = Coverage::Sometimes;
            }
        }
        Some(merged)
    }

    /// Require exactly one matching write on every arrival.
    pub fn complete(&self) -> Result<(), Error<K, V>> {
        if let Some(i) = self.coverage.iter().position(|&c| c != Coverage::Always) {
            return Err(Error::Missing(self.outputs[i].0));
        }
        Ok(())
    }
}
