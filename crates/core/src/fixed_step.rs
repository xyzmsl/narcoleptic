use std::time::Duration;

#[derive(Debug, Clone)]
pub struct FixedStep {
    step: Duration,
    accumulated: Duration,
    max_steps: u32,
}

impl FixedStep {
    pub fn new(ticks_per_second: u32, max_steps: u32) -> Self {
        assert!(ticks_per_second > 0 && max_steps > 0);
        Self {
            step: Duration::from_secs(1) / ticks_per_second,
            accumulated: Duration::ZERO,
            max_steps,
        }
    }

    pub fn step(&self) -> Duration {
        self.step
    }

    pub fn advance(&mut self, elapsed: Duration) -> u32 {
        self.accumulated += elapsed;
        let mut steps = 0;
        while self.accumulated >= self.step && steps < self.max_steps {
            self.accumulated -= self.step;
            steps += 1;
        }
        if self.accumulated >= self.step {
            self.accumulated = Duration::ZERO;
        }
        steps
    }

    pub fn alpha(&self) -> f32 {
        self.accumulated.as_secs_f32() / self.step.as_secs_f32()
    }

    pub fn until_next(&self) -> Duration {
        self.step.saturating_sub(self.accumulated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_count_does_not_depend_on_frame_rate() {
        for fps in [24, 60, 144, 1000] {
            let mut clock = FixedStep::new(50, 8);
            let ticks: u32 = (0..fps * 10)
                .map(|_| clock.advance(Duration::from_secs(1) / fps))
                .sum();
            assert!((499..=500).contains(&ticks), "{fps} fps gave {ticks} ticks");
        }
    }

    #[test]
    fn long_stall_is_capped_and_backlog_dropped() {
        let mut clock = FixedStep::new(60, 8);
        assert_eq!(clock.advance(Duration::from_secs(5)), 8);
        assert_eq!(clock.advance(Duration::ZERO), 0);
    }

    #[test]
    fn alpha_and_until_next_track_the_remainder() {
        let mut clock = FixedStep::new(50, 8);
        assert_eq!(clock.advance(Duration::from_millis(25)), 1);
        assert!((clock.alpha() - 0.25).abs() < 1e-6);
        assert_eq!(clock.until_next(), Duration::from_millis(15));
    }
}
