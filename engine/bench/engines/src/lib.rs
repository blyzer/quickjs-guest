//! What the drivers share: the same steps, clock and output as `run.c`.

use std::time::Instant;

pub fn main(run: impl Fn(&[&str]) -> String) {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("FILE REPS");
    let reps: usize = args.next().and_then(|n| n.parse().ok()).expect("FILE REPS");
    let text = std::fs::read_to_string(path).expect("read");
    // A line `//@@` splits the program into steps: the jobs of each run before the next one, and the
    // result is the last one's.
    let steps: Vec<&str> = text.split("\n//@@\n").collect();
    let (mut ms, mut result) = (Vec::new(), String::new());
    for _ in 0..reps {
        let t = Instant::now();
        result = run(&steps);
        ms.push(format!("{:.4}", t.elapsed().as_secs_f64() * 1e3));
    }
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let peak = status.lines().find_map(|l| l.strip_prefix("VmHWM:"));
    let kib = peak.and_then(|l| l.split_whitespace().next()).unwrap_or("0");
    println!(
        "{{\"ms\":[{}],\"peakKiB\":{kib},\"result\":\"{result}\"}}",
        ms.join(",")
    );
}
