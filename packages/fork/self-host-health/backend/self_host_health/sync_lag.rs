use std::collections::HashMap;
use std::time::{Duration, Instant};

const STALL_AFTER: Duration = Duration::from_secs(20 * 60);
const MAX_OBSERVATION_GAP: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub(super) struct SyncLagTracker {
    by_link: HashMap<String, Observation>,
}

struct Observation {
    local_history: u64,
    stalled_since: Instant,
    last_seen: Instant,
}

impl SyncLagTracker {
    pub(super) fn retain_links(&mut self, links: &[String]) {
        self.by_link.retain(|link, _| links.contains(link));
    }

    pub(super) fn clear(&mut self, link: &str) {
        self.by_link.remove(link);
    }

    pub(super) fn observe(
        &mut self,
        link: &str,
        local: Option<&str>,
        remote: &str,
        now: Instant,
    ) -> bool {
        let histories = local
            .and_then(|value| value.parse::<u64>().ok())
            .zip(remote.parse::<u64>().ok());
        let Some((local, remote)) = histories else {
            self.clear(link);
            return false;
        };
        if remote <= local {
            self.clear(link);
            return false;
        }

        // An idle mailbox has no obligation to advance. Start timing only after
        // observing a remote lead, and restart when local sync makes progress.
        let observation = self.by_link.entry(link.to_owned()).or_insert(Observation {
            local_history: local,
            stalled_since: now,
            last_seen: now,
        });
        if observation.local_history != local
            || now.duration_since(observation.last_seen) > MAX_OBSERVATION_GAP
        {
            observation.local_history = local;
            observation.stalled_since = now;
        }
        observation.last_seen = now;
        now.duration_since(observation.stalled_since) >= STALL_AFTER
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_mailbox_and_first_remote_change_do_not_alert() {
        let mut tracker = SyncLagTracker::default();
        let now = Instant::now();
        assert!(!tracker.observe("a", Some("10"), "10", now));
        assert!(!tracker.observe("a", Some("10"), "11", now + Duration::from_secs(3600)));
    }

    #[test]
    fn only_continuously_observed_stalled_mailbox_alerts() {
        let mut tracker = SyncLagTracker::default();
        let now = Instant::now();
        for minute in 0..20 {
            assert!(!tracker.observe(
                "a",
                Some("10"),
                "11",
                now + Duration::from_secs(minute * 60)
            ));
        }
        assert!(tracker.observe("a", Some("10"), "12", now + STALL_AFTER));
        assert!(!tracker.observe("b", Some("10"), "12", now + STALL_AFTER));
        assert!(!tracker.observe("a", Some("12"), "12", now + STALL_AFTER));
        assert!(!tracker.observe("a", Some("12"), "13", now + STALL_AFTER));
    }

    #[test]
    fn progress_observation_gaps_and_reconnect_restart_the_timer() {
        let mut tracker = SyncLagTracker::default();
        let now = Instant::now();
        for minute in 0..20 {
            tracker.observe(
                "a",
                Some("10"),
                "30",
                now + Duration::from_secs(minute * 60),
            );
        }
        assert!(!tracker.observe("a", Some("11"), "30", now + STALL_AFTER));
        assert!(!tracker.observe("a", Some("11"), "30", now + STALL_AFTER * 2));
        tracker.clear("a");
        assert!(!tracker.observe("a", Some("11"), "30", now + STALL_AFTER * 3));
        tracker.retain_links(&[]);
        assert!(!tracker.observe("a", Some("11"), "30", now + STALL_AFTER * 4));
    }

    #[test]
    fn missing_invalid_or_older_remote_cursors_do_not_alert() {
        let mut tracker = SyncLagTracker::default();
        let now = Instant::now();
        assert!(!tracker.observe("a", None, "30", now));
        assert!(!tracker.observe("a", Some("invalid"), "30", now));
        assert!(!tracker.observe("a", Some("30"), "invalid", now));
        assert!(!tracker.observe("a", Some("30"), "29", now));
    }
}
