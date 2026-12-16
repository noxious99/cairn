//! Combining text relevance with your own signals into one score.

/// Inputs to the score for one note.
#[derive(Debug, Clone, Copy)]
pub struct Signals {
    /// Text relevance (BM25, higher is better); 1.0 when there's no text query.
    pub relevance: f64,
    /// Your rank, 0-3.
    pub priority: u8,
    /// Days since the note was last updated.
    pub age_days: f64,
    /// How often you've opened it.
    pub opens: u32,
    /// How many notes link to it.
    pub backlinks: u32,
}

/// Recency halves every 90 days but never drops below 0.3, so good old notes
/// still surface.
const HALF_LIFE_DAYS: f64 = 90.0;
const RECENCY_FLOOR: f64 = 0.3;

pub fn score(s: &Signals) -> f64 {
    let recency =
        RECENCY_FLOOR + (1.0 - RECENCY_FLOOR) * 0.5f64.powf(s.age_days.max(0.0) / HALF_LIFE_DAYS);
    let priority = 1.0 + 0.5 * f64::from(s.priority);
    let usage = 1.0 + f64::from(s.opens).ln_1p();
    let links = 1.0 + 0.1 * f64::from(s.backlinks);
    s.relevance.max(0.0) * priority * recency * usage * links
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Signals {
        Signals {
            relevance: 1.0,
            priority: 0,
            age_days: 0.0,
            opens: 0,
            backlinks: 0,
        }
    }

    #[test]
    fn signals_push_score_the_right_way() {
        let b = score(&base());
        assert!(
            score(&Signals {
                priority: 3,
                ..base()
            }) > b
        );
        assert!(score(&Signals { opens: 5, ..base() }) > b);
        assert!(
            score(&Signals {
                backlinks: 2,
                ..base()
            }) > b
        );
        assert!(
            score(&Signals {
                age_days: 365.0,
                ..base()
            }) < b
        );
        assert!(
            score(&Signals {
                age_days: 10_000.0,
                ..base()
            }) >= RECENCY_FLOOR * b
        );
    }
}
