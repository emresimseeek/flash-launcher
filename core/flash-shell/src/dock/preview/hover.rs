//! When the window preview opens, switches and closes as the pointer moves between dock icons
//! and the popup. Pure timing decisions: the dock turns each [`Plan`] into one-shot timers, so
//! nothing polls while the pointer rests.

/// Delay before a preview opens when the pointer comes to a running app from elsewhere.
pub const OPEN_MS: u32 = 500;
/// Delay before the preview moves to another app while one is already open.
pub const SWITCH_MS: u32 = 100;
/// How long the preview stays after the pointer leaves the icon and the popup, so the pointer
/// can travel from one to the other.
pub const GRACE_MS: u32 = 140;
/// How long the pointer rests on a card before its window is peeked.
pub const PEEK_MS: u32 = 300;

/// What to do with one timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timer {
    /// Leave it as it is.
    Keep,
    /// (Re)start it with this many milliseconds.
    Set(u32),
    /// Stop it.
    Kill,
}

/// What to do with the open and close timers after an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// The timer that opens (or switches to) the hovered app's preview.
    pub open: Timer,
    /// The timer that closes the open preview.
    pub close: Timer,
}

const NOTHING: Plan = Plan {
    open: Timer::Keep,
    close: Timer::Keep,
};

/// A running app under the pointer: the dock view and the item's key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The dock view (monitor).
    pub view: usize,
    /// The item's key.
    pub key: String,
}

/// The hover state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hover {
    target: Option<Target>,
    shown: Option<Target>,
    on_card: bool,
    spent: bool,
}

impl Hover {
    /// The preview on screen, if any.
    #[must_use]
    pub fn shown(&self) -> Option<&Target> {
        self.shown.as_ref()
    }

    /// The pointer is over the running app `target` on the dock, or over no running app.
    pub fn on_icon(&mut self, target: Option<Target>) -> Plan {
        if target == self.target {
            return NOTHING;
        }
        self.target = target;
        self.spent = false;
        match &self.target {
            Some(t) if self.shown.as_ref() == Some(t) => Plan {
                open: Timer::Kill,
                close: Timer::Kill,
            },
            Some(_) => Plan {
                open: Timer::Set(if self.shown.is_some() {
                    SWITCH_MS
                } else {
                    OPEN_MS
                }),
                close: Timer::Kill,
            },
            None => Plan {
                open: Timer::Kill,
                close: if self.shown.is_some() && !self.on_card {
                    Timer::Set(GRACE_MS)
                } else {
                    Timer::Keep
                },
            },
        }
    }

    /// The pointer came onto (`true`) or left (`false`) the popup.
    pub fn on_card(&mut self, inside: bool) -> Plan {
        if inside == self.on_card {
            return NOTHING;
        }
        self.on_card = inside;
        if inside {
            Plan {
                open: Timer::Kill,
                close: Timer::Kill,
            }
        } else if self.shown.is_some() && self.target.as_ref() != self.shown.as_ref() {
            Plan {
                open: Timer::Keep,
                close: Timer::Set(GRACE_MS),
            }
        } else {
            NOTHING
        }
    }

    /// The icon was clicked: no preview opens for it until the pointer moves to another icon.
    pub fn clicked(&mut self) -> Plan {
        self.spent = true;
        Plan {
            open: Timer::Kill,
            close: Timer::Keep,
        }
    }

    /// The open timer fired: the preview to open now, if the pointer is still on an app.
    pub fn due_open(&mut self) -> Option<Target> {
        if self.spent || self.on_card {
            return None;
        }
        let t = self.target.clone()?;
        (self.shown.as_ref() != Some(&t)).then_some(t)
    }

    /// The close timer fired: whether the open preview closes now.
    pub fn due_close(&mut self) -> bool {
        let keep =
            self.on_card || (self.shown.is_some() && self.target.as_ref() == self.shown.as_ref());
        if keep || self.shown.is_none() {
            return false;
        }
        self.shown = None;
        true
    }

    /// A preview for `target` is now on screen.
    pub fn opened(&mut self, target: Target) {
        self.shown = Some(target);
    }

    /// The preview went away (dismissed, clicked, or its app closed).
    pub fn closed(&mut self) {
        self.shown = None;
        self.on_card = false;
    }

    /// Everything is forgotten (the docks were rebuilt).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(key: &str) -> Target {
        Target {
            view: 0,
            key: key.to_owned(),
        }
    }

    #[test]
    fn opens_after_500_ms_from_rest() {
        let mut h = Hover::default();
        let p = h.on_icon(Some(t("a")));
        assert_eq!(p.open, Timer::Set(OPEN_MS));
        // Moving within the same icon does not restart the delay.
        assert_eq!(h.on_icon(Some(t("a"))), NOTHING);
        assert_eq!(h.due_open(), Some(t("a")));
        h.opened(t("a"));
        assert_eq!(h.due_open(), None);
    }

    #[test]
    fn switches_after_100_ms_while_open() {
        let mut h = Hover::default();
        h.on_icon(Some(t("a")));
        h.opened(t("a"));
        let p = h.on_icon(Some(t("b")));
        assert_eq!(p.open, Timer::Set(SWITCH_MS));
        assert_eq!(p.close, Timer::Kill);
        assert_eq!(h.due_open(), Some(t("b")));
    }

    #[test]
    fn the_grace_lets_the_pointer_reach_the_popup() {
        let mut h = Hover::default();
        h.on_icon(Some(t("a")));
        h.opened(t("a"));
        let p = h.on_icon(None);
        assert_eq!(p.close, Timer::Set(GRACE_MS));
        // The pointer reaches a card in time: the close is cancelled.
        assert_eq!(h.on_card(true).close, Timer::Kill);
        assert!(!h.due_close());
        assert!(h.shown().is_some());
        // Leaving the popup for nowhere closes it after the grace.
        assert_eq!(h.on_card(false).close, Timer::Set(GRACE_MS));
        assert!(h.due_close());
        assert!(h.shown().is_none());
    }

    #[test]
    fn going_back_to_the_icon_keeps_it_open() {
        let mut h = Hover::default();
        h.on_icon(Some(t("a")));
        h.opened(t("a"));
        h.on_icon(None);
        h.on_card(true);
        h.on_card(false);
        let p = h.on_icon(Some(t("a")));
        assert_eq!(p.close, Timer::Kill);
        assert!(!h.due_close());
    }

    #[test]
    fn leaving_before_the_delay_opens_nothing() {
        let mut h = Hover::default();
        h.on_icon(Some(t("a")));
        let p = h.on_icon(None);
        assert_eq!(p.open, Timer::Kill);
        assert_eq!(h.due_open(), None);
        assert!(!h.due_close());
    }

    #[test]
    fn a_click_spends_the_hover() {
        let mut h = Hover::default();
        h.on_icon(Some(t("a")));
        assert_eq!(h.clicked().open, Timer::Kill);
        assert_eq!(h.due_open(), None);
        // Another icon hovers normally again.
        assert_eq!(h.on_icon(Some(t("b"))).open, Timer::Set(OPEN_MS));
        assert_eq!(h.due_open(), Some(t("b")));
    }

    #[test]
    fn closed_and_reset_forget_the_preview() {
        let mut h = Hover::default();
        h.on_icon(Some(t("a")));
        h.opened(t("a"));
        h.on_card(true);
        h.closed();
        assert!(h.shown().is_none());
        assert!(!h.due_close());
        h.reset();
        assert_eq!(h, Hover::default());
    }
}
