//! Pure sync conflict resolution shared between the server transaction and client test doubles.

/// Stored head of an item, as evaluated by the conflict rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Head {
    pub revision: i64,
    /// Effective change time in Unix seconds (`0` for a device-made default).
    pub changed_at: i64,
    pub deleted: bool,
    /// Digest of the stored value bytes (ignored when `deleted` is `true`).
    pub digest: [u8; 32],
}

/// Incoming change evaluated against the stored head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeFacts {
    pub base_revision: i64,
    /// Effective change time from [`effective_changed_at`] in Unix seconds.
    pub changed_at: i64,
    pub deleted: bool,
    /// Digest of the incoming value bytes (ignored when `deleted` is `true`).
    pub digest: [u8; 32],
    /// First-sync merge push: yields to any existing head rather than overwriting it.
    pub merge: bool,
}

/// What happened to one incoming change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Outcome {
    /// Identical to the head (or a tombstone with no head); nothing is written.
    Same,
    /// Accepted as the new head at the next revision.
    Applied,
    /// Rejected in favour of the stored head.
    Kept,
}

/// Which losing version, if any, is retained as a conflict copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConflictCopy {
    /// No conflict copy is created.
    None,
    /// The previous head lost and is kept as a conflict copy.
    Head,
    /// The incoming change lost and is kept as a conflict copy.
    Change,
}

/// Outcome of evaluating one incoming change against the current head.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Decision {
    pub outcome: Outcome,
    pub copy: ConflictCopy,
}

/// Removes a device's clock offset from its claimed edit time and caps the result at server
/// receipt time.
///
/// A `changed_at` of `0` represents a device-made default and is preserved as `0` so defaults
/// never outrank user edits. Arithmetic uses `i128` to avoid overflow on adversarial inputs.
#[must_use]
pub fn effective_changed_at(changed_at: i64, sent_at: i64, received_at: i64) -> i64 {
    if changed_at == 0 {
        return 0;
    }
    let adjusted = i128::from(changed_at) - i128::from(sent_at) + i128::from(received_at);
    let upper = i128::from(received_at).max(0);
    let clamped = adjusted.clamp(0, upper);
    // `clamped` lies in `0..=upper` where `upper <= i64::MAX`, so the conversion always succeeds.
    i64::try_from(clamped).unwrap_or(0)
}

/// Evaluates an incoming change against the item's current head.
///
/// Order of checks:
/// 1. Value equality (or tombstone with no head) yields `Same` so retries after a lost reply stay
///    idempotent.
/// 2. No head or matching `base_revision` applies unconditionally.
/// 3. Otherwise the base is behind (including an invalid base above head): merge pushes and
///    device-made defaults (`changed_at == 0`) always yield; for normal edits the strictly later
///    effective time wins and ties keep the head. Losing tombstones and losing defaults never
///    leave a conflict copy.
#[must_use]
pub fn decide(head: Option<&Head>, change: &ChangeFacts) -> Decision {
    let Some(head) = head else {
        let outcome = if change.deleted {
            Outcome::Same
        } else {
            Outcome::Applied
        };
        return Decision {
            outcome,
            copy: ConflictCopy::None,
        };
    };

    let same_value = (head.deleted && change.deleted)
        || (!head.deleted && !change.deleted && head.digest == change.digest);
    if same_value {
        return Decision {
            outcome: Outcome::Same,
            copy: ConflictCopy::None,
        };
    }

    if change.base_revision == head.revision {
        return Decision {
            outcome: Outcome::Applied,
            copy: ConflictCopy::None,
        };
    }

    if change.merge || change.changed_at == 0 {
        let copy = if change.deleted || change.changed_at == 0 {
            ConflictCopy::None
        } else {
            ConflictCopy::Change
        };
        return Decision {
            outcome: Outcome::Kept,
            copy,
        };
    }

    if change.changed_at > head.changed_at {
        let copy = if head.deleted || head.changed_at == 0 {
            ConflictCopy::None
        } else {
            ConflictCopy::Head
        };
        Decision {
            outcome: Outcome::Applied,
            copy,
        }
    } else {
        let copy = if change.deleted {
            ConflictCopy::None
        } else {
            ConflictCopy::Change
        };
        Decision {
            outcome: Outcome::Kept,
            copy,
        }
    }
}

/// Number of write-bucket tokens consumed by applying `decision`: one for an applied head write
/// plus one for a created conflict copy.
#[must_use]
pub const fn counts_as_writes(decision: &Decision) -> u32 {
    let head_write = matches!(decision.outcome, Outcome::Applied) as u32;
    let copy_write = (!matches!(decision.copy, ConflictCopy::None)) as u32;
    head_write + copy_write
}
