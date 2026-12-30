//! Transmit pacing: a minimum quiet time on the link to one node before the
//! client sends a frame, for devices that acknowledge a frame before fully
//! processing it or cannot take block-download segments at full bus speed.
//!
//! Two independent gaps, configurable using [`SdoOverrides`](crate::SdoOverrides):
//!
//! - `tx_gap`: before every RPDO and some SDO frames;
//!   not used for: SDO aborts, block-download segments, SYNC, NMT
//! - `block_segment_gap`: between block-download data segments only
//!
//! The gap is measured from the last frame on the link, not added
//! as a fixed pause, so doesn't delay when the link has already been quiet
//! for long enough. SDO frames are measured only against SDO frames,
//! so other traffic never delays them.
//!
//! A reply arriving during the wait restarts the gap for a request which
//! expects a reply, up to the client's response timeout; then it is sent anyway.

use embassy_time::Duration;

/// Coarse kind of client's TX frame
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TxKind {
    /// Any SDO request other than a block-download segment or an abort
    Sdo,
    /// Block-download data segment, sent back to back within a sub-block
    SdoBlockSegment,
    SdoAbort,
    Rpdo,
    Sync,
    Nmt,
}

impl TxKind {
    pub(crate) const fn is_sdo(self) -> bool {
        matches!(self, TxKind::Sdo | TxKind::SdoBlockSegment | TxKind::SdoAbort)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TxGaps {
    pub(crate) tx: Option<Duration>,
    pub(crate) block_segment: Option<Duration>,
}

impl TxGaps {
    pub(crate) const fn none() -> Self {
        Self { tx: None, block_segment: None }
    }

    /// The gap that applies to `kind`, if any, unpaced otherwise.
    pub(crate) const fn get(&self, kind: TxKind) -> Option<Duration> {
        match kind {
            TxKind::Sdo | TxKind::Rpdo => self.tx,
            TxKind::SdoBlockSegment => self.block_segment,
            TxKind::SdoAbort | TxKind::Sync | TxKind::Nmt => None,
        }
    }
}

// cannot be derived automatically, would pull embassy-time feature
#[cfg(feature = "defmt")]
impl defmt::Format for TxGaps {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "TxGaps {{ tx: {}us, block_segment: {}us }}",
            self.tx.map(|d| d.as_micros()),
            self.block_segment.map(|d| d.as_micros()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS1: Duration = Duration::from_millis(1);
    const MS2: Duration = Duration::from_millis(2);

    #[test]
    fn none_paces_nothing() {
        let g = TxGaps::none();
        for kind in [TxKind::Sdo, TxKind::SdoBlockSegment, TxKind::Rpdo] {
            assert_eq!(g.get(kind), None, "{kind:?}");
        }
        assert_eq!(TxGaps::default(), g);
    }

    #[test]
    fn tx_gap_covers_sdo_and_rpdo_only() {
        let g = TxGaps { tx: Some(MS2), block_segment: None };
        assert_eq!(g.get(TxKind::Sdo), Some(MS2));
        assert_eq!(g.get(TxKind::Rpdo), Some(MS2));
        assert_eq!(g.get(TxKind::SdoBlockSegment), None);
        assert_eq!(g.get(TxKind::SdoAbort), None);
        assert_eq!(g.get(TxKind::Sync), None);
        assert_eq!(g.get(TxKind::Nmt), None);
    }

    #[test]
    fn block_segment_gap_covers_block_segments_only() {
        let g = TxGaps { tx: Some(MS2), block_segment: Some(MS1) };
        assert_eq!(g.get(TxKind::SdoBlockSegment), Some(MS1));
        assert_eq!(g.get(TxKind::Sdo), Some(MS2));

        let g = TxGaps { tx: None, block_segment: Some(MS1) };
        assert_eq!(g.get(TxKind::SdoBlockSegment), Some(MS1));
        assert_eq!(g.get(TxKind::Sdo), None);
    }
}
