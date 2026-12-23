//! Microbenchmark for `syntax_workout_markdown::MarkdownDocument::parse`.

use std::hint::black_box;
use std::time::Instant;

use syntax_workout_markdown::MarkdownDocument;

fn build_large_workout(exercises: usize, sets_per_exercise: usize) -> String {
    let mut out = String::from("# 2026-04-01 Full Body Benchmark\nstatus: finished\n\n");
    for ex in 0..exercises {
        out.push_str(&format!("## Exercise {ex}\n"));
        for set in 0..sets_per_exercise {
            let weight = 60.0 + (set as f64) * 2.5;
            out.push_str(&format!("- {weight}kg × 8 @RPE 8 \"set {set}\"\n"));
        }
        out.push('\n');
    }
    out
}

fn main() {
    let sample = build_large_workout(40, 10);
    let iterations = 2_000usize;
    let start = Instant::now();
    for _ in 0..iterations {
        let doc = MarkdownDocument::parse(black_box(&sample));
        black_box(doc.exercises().len());
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_secs_f64() * 1_000_000.0 / (iterations as f64);
    let mb_per_sec =
        ((sample.len() * iterations) as f64) / (1024.0 * 1024.0) / elapsed.as_secs_f64();
    println!(
        "parse_bench: {} bytes × {} iters = {:.2} us/iter ({:.1} MiB/s)",
        sample.len(),
        iterations,
        per_iter_us,
        mb_per_sec
    );
}
