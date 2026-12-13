//! Explicit hook permissions. No CPU calling convention is assumed.
use super::*;

/// Control transfer for a register-link CPU. Stack-call profiles use Default.
#[derive(Clone, Copy, Debug, Default)]
pub enum LinkMode<'a, L> {
    /// Stack call on V30 and W65C816, paired non-linking branches on SH-2 and PSX.
    #[default]
    Default,
    /// Use the link register as an explicitly declared output.
    Clobber,
    /// Save the link in an authorized scratch output before calling. Restore
    /// it at the return site. Neither body nor replay may use the scratch.
    SaveIn(&'a L),
}

/// Authorization by physical byte identity. Addresses are mapped by the same
/// key as code, including mirrors. No access extends past the supplied bytes.
pub struct Memory<'a, C> {
    /// Bytes available to reads in the payload or replay.
    pub read: &'a [C],
    /// Bytes available to writes in the payload or replay.
    pub write: &'a [C],
    /// All physical bytes available for the frame and saves, at least the
    /// peak depth. The caller establishes the actual stack location.
    pub stack: &'a [C],
}

/// Additional evidence for a call or detour. Default grants no data accesses.
pub struct Options<'a, S: CallProfile> {
    /// Return address policy.
    pub link: LinkMode<'a, S::Location>,
    /// Optional PSX target register for an address setup and JALR. Must
    /// be a distinct scratch output, with Clobber or SaveIn linkage.
    pub target_register: Option<&'a S::Location>,
    /// Registers or flags that the payload must preserve even when killed
    /// by replay. Includes aliases. Explicit outputs cannot override this.
    pub preserve: &'a [S::Location],
    /// Exact, invariant address inputs. Supply native D, DBR, X or Y in
    /// the active width, or V30 segment, base and index registers.
    /// Neither the payload nor replay may modify a bound register.
    pub bindings: &'a [(S::Location, u32)],
    /// Optional authorizations for direct data access.
    pub memory: Option<Memory<'a, S::CodeLocation>>,
    /// Immediate previous instruction bytes for a fixed-width delayed CPU.
    /// If absent the caller certifies an independent entry with no pending
    /// result or enclosing transfer. Check every other incoming path too.
    pub preceding: Option<&'a [u8]>,
}

impl<S: CallProfile> Default for Options<'_, S> {
    fn default() -> Self {
        Self {
            link: LinkMode::Default,
            target_register: None,
            preserve: &[],
            bindings: &[],
            memory: None,
            preceding: None,
        }
    }
}

/// One concrete, non-stack data operation admitted in the generated body.
#[derive(Debug, PartialEq, Eq)]
pub struct DataAccess<C> {
    /// Body instruction index, including payload and replay.
    pub instruction: usize,
    /// Direction of the memory effect.
    pub kind: AccessKind,
    /// Every addressed byte in architectural order.
    pub addresses: Vec<C>,
}
