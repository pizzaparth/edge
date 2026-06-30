//! The `edge` command and the local lab server, as a person would use them.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};

const EDGE: &str = env!("CARGO_BIN_EXE_edge");

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("edge-test-{}-{name}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
    fn write(&self, name: &str, text: &str) -> String {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path.to_string_lossy().into_owned()
    }
    fn edge(&self, args: &[&str]) -> Output {
        Command::new(EDGE).current_dir(&self.0).args(args).output().unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}

const TREND: &str = "strategy \"Trend\"\nsignal returns(close, 252) / std(returns(close), 63)\n";

#[test]
fn test_list_report_and_rerun() {
    let f = Folder::new("runs");
    let file = f.write("trend.edge", TREND);
    let first = f.edge(&["test", &file]);
    assert!(first.status.success(), "{}", text(&first));
    assert!(text(&first).contains("REJECTED") && text(&first).contains("Attempts counted: 1"));
    // The second strategy on the same data has to clear a higher bar.
    let other = f.write("other.edge", "signal -returns(close, 5) / std(returns(close), 63)\n");
    assert!(text(&f.edge(&["test", &other])).contains("Attempts counted: 2"));

    // A strategy that was tried before is not a new attempt.
    assert!(text(&f.edge(&["test", &file])).contains("Attempts counted: 2"));
    fs::remove_dir_all(f.0.join("runs").join(&text(&f.edge(&["runs"]))[..12])).unwrap();

    let runs = text(&f.edge(&["runs"]));
    assert_eq!(runs.lines().count(), 2);
    // Deleting an experiment leaves its line in the log, and still counts.
    let log = text(&f.edge(&["log"]));
    assert_eq!(log.lines().count(), 3);
    let third = f.write("third.edge", "signal returns(close, 90)\n");
    assert!(text(&f.edge(&["test", &third])).contains("Attempts counted: 3"));
    let runs = text(&f.edge(&["runs"]));
    let id = runs.lines().find(|l| l.contains("Trend")).unwrap()[..12].to_string();
    let again = f.edge(&["rerun", &id[..6]]);
    assert!(again.status.success() && text(&again).contains("Every number matches."));
    assert!(f.edge(&["report", &id, "--out", "r.html"]).status.success());
    assert!(fs::read_to_string(f.0.join("r.html")).unwrap().contains("<h1>Trend</h1>"));

    // A changed number in the file must be noticed.
    let path = f.0.join("runs").join(&id).join("experiment.json");
    let json = fs::read_to_string(&path).unwrap();
    let hash = json.split("\"resultHash\":\"").nth(1).unwrap()[..64].to_string();
    fs::write(&path, json.replace(&hash, &"0".repeat(64))).unwrap();
    let changed = f.edge(&["rerun", &id]);
    assert!(!changed.status.success() && text(&changed).contains("The results differ."));
}

#[test]
fn mistakes_are_explained() {
    let f = Folder::new("mistakes");
    let bad = f.write("bad.edge", "signal clsoe / open\n");
    let o = f.edge(&["check", &bad]);
    assert!(!o.status.success());
    assert!(text(&o).contains("^^^^^") && text(&o).contains("Did you mean \"close\"?"));
    for (args, message) in [
        (vec!["test", "missing.edge"], "Cannot read missing.edge"),
        (vec!["data", "--data", "nothing.csv"], "no dataset or file"),
        (vec!["search", "--budget", "3"], "20 to 100,000"),
        (vec!["search", "--families", "magic"], "\"magic\""),
        (vec!["show", "abc"], "No run starts with"),
        (vec!["data", "--data", "sim:1:magic"], "none, momentum, or reversal"),
    ] {
        let o = f.edge(&args);
        assert!(!o.status.success() && text(&o).contains(message), "{args:?}: {}", text(&o));
    }
}

#[test]
fn own_data() {
    let f = Folder::new("own");
    let mut rows = String::from("date,AAA,BBB,CCC\n");
    let mut p = [100.0f64, 50.0, 20.0];
    for i in 0..1500 {
        for (k, v) in p.iter_mut().enumerate() {
            *v *= 1.0 + 0.01 * f64::from((i * (k as i32 * 7 + 13)) % 11 - 5) / 5.0;
        }
        let day = edge::data::date::format(15_000 + i);
        rows += &format!("{day},{},{},{}\n", p[0], p[1], p[2]);
    }
    let csv = f.write("mine.csv", &rows);
    let file = f.write("s.edge", "signal returns(close, 5)\n");
    let o = f.edge(&["test", &file, "--data", &csv]);
    assert!(o.status.success(), "{}", text(&o));
    let id = text(&f.edge(&["runs"]))[..12].to_string();
    assert!(text(&f.edge(&["rerun", &id])).contains("Add --data with its path."));
    assert!(f.edge(&["rerun", &id, "--data", &csv]).status.success());
}

/// A lab server that stops when the test ends.
struct Lab(Child, u16);

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Lab {
    fn start(f: &Folder) -> Lab {
        f.write("site/index.html", "<h1>home</h1>");
        f.write("site/lab/index.html", "<h1>lab</h1>");
        f.write("secret.txt", "secret");
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut child = Command::new(EDGE)
            .current_dir(&f.0)
            .args(["lab", "--site", "site", "--port", &port.to_string()])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // The first line is printed once the port is open.
        let mut line = String::new();
        BufReader::new(child.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
        assert!(line.contains(&port.to_string()));
        Lab(child, port)
    }

    /// Returns the status and the body.
    fn send(&self, method: &str, path: &str, headers: &str, body: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", self.1)).unwrap();
        let host = if headers.contains("Host:") {
            String::new()
        } else {
            format!("Host: localhost:{}\r\n", self.1)
        };
        write!(
            s,
            "{method} {path} HTTP/1.1\r\n{host}{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut answer = vec![];
        s.read_to_end(&mut answer).unwrap();
        let answer = String::from_utf8_lossy(&answer).into_owned();
        let status = answer[9..12].parse().unwrap();
        (status, answer.split_once("\r\n\r\n").map_or(String::new(), |a| a.1.to_string()))
    }
}

#[test]
fn the_lab_server() {
    let f = Folder::new("lab");
    let file = f.write("trend.edge", TREND);
    assert!(f.edge(&["test", &file]).status.success());
    let id = text(&f.edge(&["runs"]))[..12].to_string();
    let json = fs::read_to_string(f.0.join("runs").join(&id).join("experiment.json")).unwrap();
    let lab = Lab::start(&f);

    assert!(lab.send("GET", "/", "", "").1.contains("home"));
    assert!(lab.send("GET", "/lab/", "", "").1.contains("lab"));
    assert_eq!(lab.send("GET", "/missing", "", "").0, 404);
    for path in ["/../secret.txt", "/lab/../../secret.txt", "/%2e%2e/secret.txt", "//etc/passwd"] {
        let (status, body) = lab.send("GET", path, "", "");
        assert!(status >= 400 && !body.contains("secret") && !body.contains("root:"), "{path}");
    }
    assert!(lab.send("GET", "/api/health", "", "").1.contains("\"edge\":true"));
    assert!(lab.send("GET", "/api/experiments", "", "").1.contains(&id));

    // Another site can point its own name at this address, or send requests without a header.
    assert_eq!(lab.send("GET", "/api/experiments", "Host: evil.example\r\n", "").0, 403);
    let path = format!("/api/experiments/{id}");
    assert_eq!(lab.send("DELETE", &path, "", "").0, 403);
    assert_eq!(lab.send("PUT", &path, "", &json).0, 403);

    let own = "X-Edge: 1\r\n";
    assert_eq!(lab.send("DELETE", &path, own, "").0, 200);
    assert_eq!(lab.send("GET", "/api/experiments", "", "").1.trim(), "[]");
    assert_eq!(lab.send("PUT", &path, own, &json).0, 200);
    assert!(lab.send("GET", "/api/experiments", "", "").1.contains(&id));
    assert_eq!(lab.send("PUT", &path, own, "{}").0, 400);

    // The log keeps what was removed, and takes lines for searches that were stopped.
    let log = lab.send("GET", "/api/ledger", "", "").1;
    assert!(log.contains(&id));
    let line = log.trim().trim_start_matches('[').trim_end_matches(']');
    let line = line.replace(&id, "search-1").replace("\"tried\":\"", "\"tried\":\"x");
    assert_eq!(lab.send("POST", "/api/ledger", "", &line).0, 403);
    assert_eq!(lab.send("POST", "/api/ledger", own, "{}").0, 400);
    assert_eq!(lab.send("POST", "/api/ledger", own, &line).0, 200);
    assert_eq!(lab.send("POST", "/api/ledger", own, &line).0, 200);
    assert_eq!(lab.send("DELETE", "/api/ledger", own, "").0, 404);
    assert_eq!(text(&f.edge(&["log"])).lines().count(), 2);
    assert_eq!(lab.send("PUT", "/api/experiments/000000000000", own, &json).0, 400);
    assert_eq!(lab.send("PUT", "/api/experiments/..%2f..%2fx", own, &json).0, 404);
}
