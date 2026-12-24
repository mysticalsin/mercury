//! The limits of the reading process, each with a file that would break it.

use std::time::{Duration, Instant};

use workspace_core::reading::{self, Limits, Why};

use crate::outside;

fn pdf(data: &[u8], limits: Limits) -> Result<String, Why> {
    reading::pdf(data, 150, 1_000_000, limits)
}

#[test]
fn the_limits_are_those_promised() {
    let limits = Limits::default();
    let megabytes = if cfg!(target_os = "macos") { 512 } else { 256 };
    assert_eq!((limits.time, limits.memory), (Duration::from_secs(30), megabytes << 20));
}

#[test]
fn a_reading_that_takes_too_long_is_ended_and_no_more_than_two_run_at_once() {
    let limits = Limits { time: Duration::from_secs(2), ..Limits::default() };
    let began = Instant::now();
    let readers: Vec<_> = (0..4)
        .map(|number| {
            // A file of its own for each, or what one learned would answer the next.
            let mut file = outside::takes_forever();
            file.extend(vec![b'\n'; number + 1]);
            std::thread::spawn(move || pdf(&file, limits))
        })
        .collect();
    for reader in readers {
        assert_eq!(reader.join().unwrap(), Err(Why::Slow));
    }
    let took = began.elapsed();
    assert!(took >= Duration::from_secs(4) && took < Duration::from_secs(20), "{took:?}");
    assert_eq!(pdf(&outside::says("still here"), Limits::default()).unwrap().trim(), "still here");
}

#[test]
fn a_file_waits_for_its_turn_no_longer_than_it_may_and_is_read_later() {
    let slow = Limits { time: Duration::from_secs(4), ..Limits::default() };
    let readers: Vec<_> = (0..2)
        .map(|number| {
            let mut file = outside::takes_forever();
            file.extend(vec![b'\n'; number + 100]);
            std::thread::spawn(move || pdf(&file, slow))
        })
        .collect();
    std::thread::sleep(Duration::from_secs(1));
    let (began, file) = (Instant::now(), outside::says("no hurry"));
    let hurried = Limits { turn: Duration::from_millis(200), ..Limits::default() };
    assert_eq!(pdf(&file, hurried), Err(Why::Unavailable));
    assert!(began.elapsed() < Duration::from_secs(2), "{:?}", began.elapsed());
    for reader in readers {
        assert_eq!(reader.join().unwrap(), Err(Why::Slow));
    }
    assert_eq!(pdf(&file, Limits::default()).unwrap().trim(), "no hurry");
}

#[test]
fn a_file_is_tried_again_when_a_person_asks_for_it() {
    let file = outside::takes_forever();
    let short = Limits { time: Duration::from_millis(500), ..Limits::default() };
    let took = || {
        let began = Instant::now();
        assert_eq!(pdf(&file, short), Err(Why::Slow));
        began.elapsed()
    };
    assert!(took() >= Duration::from_millis(500));
    assert!(took() < Duration::from_millis(400), "it is not tried by every search");
    reading::try_again(&file);
    assert!(took() >= Duration::from_millis(500));
}

#[test]
fn memory_is_bounded_and_the_next_file_is_read() {
    let small = Limits { memory: 64 << 20, ..Limits::default() };
    assert_eq!(pdf(&outside::unpacks_to(200), small), Err(Why::TooLarge));
    assert_eq!(pdf(&outside::unpacks_to(3_000), Limits::default()), Err(Why::TooLarge));
    assert_eq!(pdf(&outside::says("after"), small).unwrap().trim(), "after");
}

#[test]
fn a_file_that_stops_the_reader_is_not_tried_again() {
    let file = outside::draws_itself();
    let first = pdf(&file, Limits::default());
    assert!(matches!(first, Err(Why::Crashed | Why::TooLarge)), "{first:?}");
    let began = Instant::now();
    assert_eq!(pdf(&file, Limits::default()), first);
    assert!(began.elapsed() < Duration::from_millis(100), "{:?}", began.elapsed());
}

#[test]
fn three_hundred_small_documents_are_read_by_a_process_that_stays() {
    let documents: Vec<Vec<u8>> = (0..300).map(|number| outside::says(&format!("paper {number}"))).collect();
    let began = Instant::now();
    for (number, document) in documents.iter().enumerate() {
        assert_eq!(pdf(document, Limits::default()).unwrap().trim(), format!("paper {number}"));
    }
    let took = began.elapsed();
    println!("300 small PDFs: {took:?}");
    // Starting a process for each would take far longer.
    assert!(took < Duration::from_secs(20), "{took:?}");
}
