use std::time::Instant;

pub use joyshockrust_bridge::benchmark::{
    Benchmark, DEFAULT_TIMEOUT, MAX_REPORTS, MAX_TIMEOUT_SECONDS, ResourceTotals,
};
use nix::sys::{
    resource::{UsageWho, getrusage},
    time::TimeValLike,
};

/// Record the process resources used since `start`.
pub fn finish_resources(benchmark: &mut Benchmark, start: Option<ResourceSnapshot>) {
    benchmark.set_resources(
        start.and_then(|start| ResourceSnapshot::capture().map(|end| end.since(start))),
    );
}

pub struct ResourceSnapshot {
    timestamp: Instant,
    user_us: i64,
    system_us: i64,
    peak_rss_kib: u64,
}

impl ResourceSnapshot {
    pub fn capture() -> Option<Self> {
        let timestamp = Instant::now();
        let usage = getrusage(UsageWho::RUSAGE_SELF).ok()?;
        Some(Self {
            timestamp,
            user_us: usage.user_time().num_microseconds(),
            system_us: usage.system_time().num_microseconds(),
            peak_rss_kib: u64::try_from(usage.max_rss()).ok()?,
        })
    }

    fn since(self, start: Self) -> ResourceTotals {
        ResourceTotals {
            wall: self.timestamp.duration_since(start.timestamp),
            user_us: self.user_us - start.user_us,
            system_us: self.system_us - start.system_us,
            peak_rss_kib: self.peak_rss_kib,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn resource_totals_use_cpu_deltas_and_the_final_process_peak() {
        let timestamp = Instant::now();
        let start = ResourceSnapshot {
            timestamp,
            user_us: 500_000,
            system_us: 20_000,
            peak_rss_kib: 3500,
        };
        let end = ResourceSnapshot {
            timestamp: timestamp + Duration::from_secs(2),
            user_us: 516_000,
            system_us: 24_000,
            peak_rss_kib: 3900,
        };
        let totals = end.since(start);
        assert_eq!(totals.wall, Duration::from_secs(2));
        assert_eq!((totals.user_us, totals.system_us), (16_000, 4000));
        assert_eq!(totals.peak_rss_kib, 3900);
    }
}
