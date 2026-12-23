//! How fast one key may ask.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

pub const PER_MINUTE: usize = 120;
const MINUTE: Duration = Duration::from_secs(60);

/// When each key's requests of the last minute came in. Kept while the program runs.
static SEEN: LazyLock<Mutex<HashMap<String, VecDeque<Instant>>>> = LazyLock::new(Mutex::default);

/// Lets `asked` requests of this key in, or says in how many seconds there is room.
pub fn admit(key: &str, asked: usize) -> Result<(), u64> {
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    room(seen.entry(key.into()).or_default(), asked, Instant::now())
}

/// A refused request is not counted, so waiting always helps.
fn room(times: &mut VecDeque<Instant>, asked: usize, now: Instant) -> Result<(), u64> {
    while times.front().is_some_and(|at| now.duration_since(*at) >= MINUTE) {
        times.pop_front();
    }
    let over = (times.len() + asked).saturating_sub(PER_MINUTE);
    if over > 0 {
        // Room comes when enough of the oldest are a minute old.
        let left = times.get(over - 1).map_or(MINUTE, |at| MINUTE - now.duration_since(*at));
        return Err(left.as_secs() + u64::from(left.subsec_nanos() > 0));
    }
    times.extend(std::iter::repeat_n(now, asked));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hundred_and_twenty_a_minute_and_then_a_time_to_come_back() {
        let (mut times, start) = (VecDeque::new(), Instant::now());
        for _ in 0..PER_MINUTE {
            room(&mut times, 1, start).unwrap();
        }
        assert_eq!(room(&mut times, 1, start + Duration::from_millis(100)), Err(60));
        assert_eq!(room(&mut times, 1, start + Duration::from_secs(45)), Err(15));
        room(&mut times, 1, start + MINUTE).unwrap();
        assert_eq!(room(&mut VecDeque::new(), PER_MINUTE + 1, start), Err(60), "a list larger than a minute allows never fits");
    }
}
