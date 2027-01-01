//! Pairing and lifecycle decisions. Android retains the device store, keystore,
//! UI handles and coroutine cancellation. This module owns no JVM references.

pub(super) fn valid_key(key: &[u8]) -> bool {
    key.len() == 64 && key.iter().all(u8::is_ascii_hexdigit)
}

pub(super) fn paired_address(
    ip: &[u8],
    relay_only: bool,
    has_certificate: bool,
    key: &[u8],
) -> Option<[u8; 4]> {
    if relay_only || !has_certificate || !valid_key(key) {
        return None;
    }
    super::private_ip(str::from_utf8(ip).ok()?)
}

pub(super) const NO_TARGET: i32 = -1;
pub(super) const DROPPED_TARGET: i32 = -2;

/// A disappeared selection is cleared without silently connecting another PC.
/// Do not clear it just because the activity is hidden or the service took over.
pub(super) fn target(
    visible: bool,
    service: bool,
    paused: bool,
    count: i32,
    explicit: bool,
    index: i32,
) -> i32 {
    if !visible || service || paused || count < 0 {
        return NO_TARGET;
    }
    if explicit {
        return if (0..count).contains(&index) {
            index
        } else {
            DROPPED_TARGET
        };
    }
    if count == 1 { 0 } else { NO_TARGET }
}

#[repr(i32)]
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ServiceAction {
    Stop = -1,
    Keep = 0,
    Start = 1,
    UserStop = 2,
}

/// A second visible controller cannot replace an existing background owner.
/// Invalid or duplicate requests leave the existing owner untouched.
pub(super) fn service_action(
    stop: bool,
    owner: bool,
    same_owner: bool,
    visible: bool,
    notifications: bool,
) -> ServiceAction {
    use ServiceAction::*;
    if stop {
        UserStop
    } else if !visible || !notifications {
        if owner { Keep } else { Stop }
    } else if !owner {
        Start
    } else if same_owner {
        Keep
    } else {
        Stop
    }
}

pub(super) const STOP_SYNC: i64 = -1;
pub(super) const KEEP_BACKOFF: i64 = -2;

/// Zero resets the delay, positive values open a fresh session after a delay.
/// The WindSend protocol determines whether a close code permits recovery.
pub(super) fn recovery_ms(
    running: bool,
    active: bool,
    closed: bool,
    recoverable: bool,
    previous: i64,
) -> i64 {
    if active {
        0
    } else if !running || !closed {
        KEEP_BACKOFF
    } else if !recoverable {
        STOP_SYNC
    } else {
        previous.saturating_mul(2).clamp(3_000, 48_000)
    }
}

/// The background permission never implies permission to read a locked device.
pub(super) fn clipboard_access(
    same_visit: bool,
    disposed: bool,
    paused: bool,
    visible: bool,
    focused: bool,
    background: bool,
    unlocked: bool,
) -> bool {
    same_visit && !disposed && !paused && (visible && focused || background && unlocked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_require_a_direct_paired_endpoint() {
        let k = [b'A'; 64];
        let ip = b"192.168.88.10";
        assert_eq!(
            paired_address(ip, false, true, &k),
            Some([192, 168, 88, 10])
        );
        assert_eq!(paired_address(ip, true, true, &k), None);
        assert_eq!(paired_address(ip, false, false, &k), None);
        assert_eq!(paired_address(ip, false, true, &k[1..]), None);
        assert_eq!(paired_address(ip, false, true, &[b'x'; 64]), None);
        assert_eq!(paired_address(b"127.0.0.1", false, true, &k), None);
    }

    #[test]
    fn only_one_visible_peer_can_be_selected_implicitly() {
        for count in 0..=3 {
            assert_eq!(
                target(true, false, false, count, false, -1),
                if count == 1 { 0 } else { NO_TARGET }
            );
        }
        assert_eq!(target(true, false, false, 3, true, 2), 2);
        assert_eq!(target(true, false, false, 1, true, -1), DROPPED_TARGET);
        assert_eq!(target(true, false, false, 1, true, 1), DROPPED_TARGET);
        assert_eq!(target(false, false, false, 0, true, -1), NO_TARGET);
        assert_eq!(target(true, true, false, 0, true, -1), NO_TARGET);
        assert_eq!(target(true, false, true, 1, false, -1), NO_TARGET);
    }

    #[test]
    fn a_live_controller_is_exclusive_and_notifications_are_required() {
        use ServiceAction::*;
        assert_eq!(service_action(false, false, false, true, true), Start);
        assert_eq!(service_action(false, false, false, true, false), Stop);
        assert_eq!(service_action(false, false, false, false, true), Stop);
        assert_eq!(service_action(false, true, true, true, true), Keep);
        assert_eq!(service_action(false, true, false, false, false), Keep);
        assert_eq!(service_action(false, true, false, true, true), Stop);
        assert_eq!(service_action(true, true, false, false, false), UserStop);
    }

    #[test]
    fn only_recoverable_closures_retry_and_success_resets_backoff() {
        let mut previous = 0;
        for expected in [3000, 6000, 12000, 24000, 48000, 48000] {
            previous = recovery_ms(true, false, true, true, previous);
            assert_eq!(previous, expected);
        }
        assert_eq!(recovery_ms(true, false, true, false, previous), STOP_SYNC);
        assert_eq!(
            recovery_ms(false, false, true, true, previous),
            KEEP_BACKOFF
        );
        assert_eq!(
            recovery_ms(true, false, false, true, previous),
            KEEP_BACKOFF
        );
        assert_eq!(recovery_ms(true, true, false, false, previous), 0);
        assert_eq!(recovery_ms(true, false, true, true, i64::MAX), 48000);
    }

    #[test]
    fn permission_is_scoped_to_an_active_visit() {
        for mask in 0..128 {
            let bit = |n| mask & (1 << n) != 0;
            let expected = if !bit(0) || bit(1) || bit(2) {
                false
            } else if bit(3) && bit(4) {
                true
            } else {
                bit(5) && bit(6)
            };
            assert_eq!(
                clipboard_access(bit(0), bit(1), bit(2), bit(3), bit(4), bit(5), bit(6)),
                expected
            );
        }
    }
}
