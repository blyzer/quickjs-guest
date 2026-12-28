//! Drive a session from a list of commands on standard input, one a line, with every text in hexadecimal and `-`
//! for an empty one, and print what the host sees. The shipped module can be driven with the same commands, to
//! compare the two.
//!
//! ```text
//! eval SOURCE FILE | evalc SOURCE FILE | poll | settle ID KIND PAYLOAD EXTRA
//! setjson NAME JSON | setf64 NAME NUMBER | reply BYTES    (the answer to the next hostSync)
//! ```

use fabric_engine::session::{Options, Session};
use fabric_engine::vm::host::Host;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::Read;
use std::rc::Rc;

#[derive(Default)]
struct Log {
    lines: Vec<String>,
    replies: VecDeque<Vec<u8>>,
}

struct Recorder(Rc<RefCell<Log>>);

fn hex(bytes: &[u8]) -> String {
    match bytes {
        [] => "-".to_string(),
        _ => bytes.iter().map(|b| format!("{b:02x}")).collect(),
    }
}

fn unhex(text: &str) -> Vec<u8> {
    let digit = |b: u8| (b as char).to_digit(16).expect("hexadecimal") as u8;
    match text {
        "-" => Vec::new(),
        _ => text
            .as_bytes()
            .chunks(2)
            .map(|p| digit(p[0]) << 4 | digit(p[1]))
            .collect(),
    }
}

impl Host for Recorder {
    fn call(&mut self, promise: u32, reference: &str, args_json: &str) {
        let line = format!(
            "call {promise} {} {}",
            hex(reference.as_bytes()),
            hex(args_json.as_bytes())
        );
        self.0.borrow_mut().lines.push(line);
    }

    fn sync(&mut self, op: &str, arg: &str, out: &mut [u8]) -> i32 {
        let mut log = self.0.borrow_mut();
        let size = log.replies.front().map_or(0, Vec::len);
        if !out.is_empty() || size == 0 {
            let line = format!("sync {} {}", hex(op.as_bytes()), hex(arg.as_bytes()));
            log.lines.push(line);
        }
        if !out.is_empty() {
            let reply = log.replies.pop_front().unwrap_or_default();
            out.copy_from_slice(&reply);
        }
        size as i32
    }

    fn print(&mut self, line: &str) {
        self.0
            .borrow_mut()
            .lines
            .push(format!("print {}", hex(line.as_bytes())));
    }

    fn now_us(&mut self) -> f64 {
        0.0
    }
}

fn run() {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).expect("commands");
    let log = Rc::new(RefCell::new(Log::default()));
    let options = Options {
        memory: 64 << 20,
        stress_gc: std::env::args().any(|a| a == "--stress-gc"),
        ..Options::default()
    };
    let mut s = Session::new(Box::new(Recorder(log.clone())), options).expect("a session");
    for line in text.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        let bytes = |i: usize| words.get(i).map_or(Vec::new(), |w| unhex(w));
        let number = |i: usize| words[i].parse::<i64>().expect("a number");
        let status = match words[0] {
            "eval" => s.eval(&bytes(1), &bytes(2)) as i32,
            "evalc" => s.eval_now(&bytes(1), &bytes(2)) as i32,
            "poll" => s.poll() as i32,
            "settle" => {
                s.settle(number(1) as u32, number(2) as i32, &bytes(3), &bytes(4));
                0
            }
            "setjson" => i32::from(s.set_json(&bytes(1), &bytes(2))) - 1,
            "setf64" => i32::from(s.set_f64(&bytes(1), words[2].parse().expect("a number"))) - 1,
            "reply" => {
                log.borrow_mut().replies.push_back(bytes(1));
                continue;
            }
            other => panic!("no command {other}"),
        };
        s.check().expect("everything counted");
        let line = format!("{} {status} {} {}", words[0], s.kind() as i32, hex(s.result()));
        log.borrow_mut().lines.push(line);
    }
    for line in &log.borrow().lines {
        println!("{line}");
    }
}

fn main() {
    // As the other command-line tools: the engine counts for a stack of a megabyte on wasm32, and debug builds
    // take far more.
    let run = std::thread::Builder::new().stack_size(64 << 20).spawn(run);
    run.expect("a thread").join().expect("a run");
}
