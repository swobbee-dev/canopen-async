//! Transmit pacing: a minimum quiet time on the link to one node
//! before the sending a frame of a given TX kind
//!
//! Rationale: some devices acknowledge a frame before fully processing it,
//! or cannot take a burst of block-download segments at full bus speed.
//! For those, a [`TxGaps`] table defines, for each [`TxKind`],
//! how long a node must have been quiet before the client sends
//!
//! The gap is measured from the last frame on the link, not added as a fixed
//! pause, so it costs nothing when the link has already been quiet for long
//! enough (like after idle).

use embassy_time::Duration;

/// Kind of a client's TX frame
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum TxKind {
    /// First request of SDO transfer:
    /// expedited up/dl, segmented dl initiate, block up/dl initiate
    SdoInitiate,
    /// Segmented transfer: a segment, or a segment request
    SdoSegment,
    /// Block download data segment:
    /// sent back to back within a sub-block, with no reply in between
    SdoBlockSegment,
    /// Block transfer control frames:
    /// start upload, sub-block ack, end-of-upload, end-of-download
    SdoBlockControl,
    /// SDO abort: (never delayed) a gap set for it is ignored
    SdoAbort,
    /// RPDO addressed to the node
    Rpdo,
    /// SYNC (broadcast to the whole bus)
    Sync,
    /// NMT command
    Nmt,
}

impl TxKind {
    const COUNT: usize = TxKind::Nmt as usize + 1;

    #[cfg_attr(not(feature = "defmt"), allow(dead_code))]
    const ALL: [TxKind; TxKind::COUNT] = [
        TxKind::SdoInitiate,
        TxKind::SdoSegment,
        TxKind::SdoBlockSegment,
        TxKind::SdoBlockControl,
        TxKind::SdoAbort,
        TxKind::Rpdo,
        TxKind::Sync,
        TxKind::Nmt,
    ];

    /// Kinds that [`TxGaps::all`] sets
    const PACED_BY_ALL: [TxKind; 5] = [
        TxKind::SdoInitiate,
        TxKind::SdoSegment,
        TxKind::SdoBlockSegment,
        TxKind::SdoBlockControl,
        TxKind::Rpdo,
    ];

    /// frame part of SDO transfer?
    pub const fn is_sdo(self) -> bool {
        matches!(
            self,
            TxKind::SdoInitiate
                | TxKind::SdoSegment
                | TxKind::SdoBlockSegment
                | TxKind::SdoBlockControl
                | TxKind::SdoAbort
        )
    }
}

/// Minimum quiet time on the link before sending a frame, per [`TxKind`]
///
/// Built with `const` methods, example:
///
/// ```
/// use canopen_async::{TxGaps, TxKind};
/// use embassy_time::Duration;
///
/// // 2 ms before every SDO frame and RPDO,
/// // but 1 ms between block-download segments
/// // SYNC and NMT are not paced
/// const GAPS: TxGaps = TxGaps::all(Duration::from_millis(2))
///     .set(TxKind::SdoBlockSegment, Duration::from_millis(1));
///
/// // OR everything `all` covers except RPDO.
/// const SDO_ONLY: TxGaps = TxGaps::all(Duration::from_millis(2)).clear(TxKind::Rpdo);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TxGaps {
    gaps: [Option<Duration>; TxKind::COUNT],
}

impl TxGaps {
    /// No pacing for any kind
    pub const fn none() -> Self {
        Self { gaps: [None; TxKind::COUNT] }
    }

    /// A `gap` for every kind it makes sense to pace per node:
    /// all SDO frames except aborts, and RPDOs
    /// SYNC and NMT are left unpaced:
    /// SYNC is a bus-wide clock, NMT has no reply
    pub const fn all(gap: Duration) -> Self {
        let mut s = Self::none();
        let mut i = 0;
        while i < TxKind::PACED_BY_ALL.len() {
            s.gaps[TxKind::PACED_BY_ALL[i] as usize] = Some(gap);
            i += 1;
        }
        s
    }

    /// Set the gap for one TX kind
    pub const fn set(mut self, kind: TxKind, gap: Duration) -> Self {
        self.gaps[kind as usize] = Some(gap);
        self
    }

    /// Remove the gap for one TX kind
    pub const fn clear(mut self, kind: TxKind) -> Self {
        self.gaps[kind as usize] = None;
        self
    }

    /// The gap that applies to `kind`, if any
    /// Always `None` for [`TxKind::SdoAbort`]
    pub const fn get(&self, kind: TxKind) -> Option<Duration> {
        match kind {
            TxKind::SdoAbort => None,
            _ => self.gaps[kind as usize],
        }
    }
}

#[cfg(feature = "defmt")]
impl defmt::Format for TxGaps {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "TxGaps {{");
        for kind in TxKind::ALL {
            if let Some(gap) = self.get(kind) {
                defmt::write!(f, " {}: {}us", kind, gap.as_micros());
            }
        }
        defmt::write!(f, " }}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS2: Duration = Duration::from_millis(2);

    #[test]
    fn all_covers_sdo_and_rpdo_but_not_sync_nmt_abort() {
        let g = TxGaps::all(MS2);
        for kind in TxKind::PACED_BY_ALL {
            assert_eq!(g.get(kind), Some(MS2), "{kind:?}");
        }
        assert_eq!(g.get(TxKind::Sync), None);
        assert_eq!(g.get(TxKind::Nmt), None);
        assert_eq!(g.get(TxKind::SdoAbort), None);
    }

    #[test]
    fn set_and_clear_override_single_kinds() {
        let g = TxGaps::all(MS2)
            .set(TxKind::SdoBlockSegment, Duration::from_millis(1))
            .clear(TxKind::Rpdo)
            .set(TxKind::Sync, MS2);
        assert_eq!(g.get(TxKind::SdoBlockSegment), Some(Duration::from_millis(1)));
        assert_eq!(g.get(TxKind::SdoInitiate), Some(MS2));
        assert_eq!(g.get(TxKind::Rpdo), None);
        assert_eq!(g.get(TxKind::Sync), Some(MS2));
    }

    #[test]
    fn abort_is_never_paced() {
        assert_eq!(TxGaps::none().set(TxKind::SdoAbort, MS2).get(TxKind::SdoAbort), None);
    }

    #[test]
    fn all_lists_every_kind_in_discriminant_order() {
        // The exhaustive match fails to compile when a variant is added (update COUNT)
        for (i, kind) in TxKind::ALL.into_iter().enumerate() {
            match kind {
                TxKind::SdoInitiate
                | TxKind::SdoSegment
                | TxKind::SdoBlockSegment
                | TxKind::SdoBlockControl
                | TxKind::SdoAbort
                | TxKind::Rpdo
                | TxKind::Sync
                | TxKind::Nmt => assert_eq!(kind as usize, i, "{kind:?}"),
            }
        }
    }

    #[test]
    fn default_is_none() {
        assert_eq!(TxGaps::default(), TxGaps::none());
    }
}
