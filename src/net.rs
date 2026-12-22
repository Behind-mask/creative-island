//! Web requests through the system's `curl` (on Windows 10 and later and on Linux).
//! Everything about a request, address and keys included, goes to curl on its standard
//! input: other programs can read a command line, but not that.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Stdio};
use std::time::Duration;

use crate::i18n::{t, tf};

const DEFAULT_LIMIT: usize = 10_000_000;

/// A request. (No Debug on purpose: it may hold a key.)
pub struct Request {
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
    timeout: Duration,
    limit: usize,
    allow_http: bool,
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

#[allow(dead_code)] // the pages that go online come with phase 2
impl Request {
    pub fn get(url: &str) -> Request {
        Request { url: url.into(), headers: Vec::new(), body: None, timeout: Duration::from_secs(20), limit: DEFAULT_LIMIT, allow_http: false }
    }

    pub fn post(url: &str, body: String) -> Request {
        Request { body: Some(body), ..Request::get(url) }
    }

    pub fn header(mut self, name: &str, value: &str) -> Request {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// For the whole answer; when streaming, for the next part of it.
    pub fn timeout(mut self, t: Duration) -> Request {
        self.timeout = t;
        self
    }

    /// The largest answer to take, in bytes.
    pub fn limit(mut self, bytes: usize) -> Request {
        self.limit = bytes;
        self
    }

    /// Unencrypted addresses too: only for links the user entered (calendars) and covers.
    pub fn allow_http(mut self) -> Request {
        self.allow_http = true;
        self
    }

    fn secret(&self) -> bool {
        self.headers.iter().any(|(n, _)| {
            let n = n.to_ascii_lowercase();
            ["auth", "key", "token", "secret", "cookie"].iter().any(|w| n.contains(w))
        })
    }

    fn host(&self) -> &str {
        let rest = self.url.split_once("://").map_or("", |(_, r)| r);
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        host.rsplit('@').next().unwrap_or("")
    }

    /// The request in the form of a curl configuration file.
    fn config(&self, streaming: bool) -> Result<String, String> {
        let scheme = self.url.split_once("://").map(|(s, _)| s.to_ascii_lowercase()).unwrap_or_default();
        let local_test = cfg!(test) && self.url.starts_with("http://127.0.0.1:");
        let http = self.allow_http || local_test;
        if !(scheme == "https" || scheme == "http" && http) || self.host().is_empty() {
            return Err(t("net.no_address").into());
        }
        if self.url.chars().any(|c| c.is_control()) {
            return Err("the address has a line break in it".into());
        }
        let protocols = if http { "=http,https" } else { "=https" };
        let mut out = String::new();
        let mut set = |name: &str, value: &str| {
            out.push_str(name);
            out.push_str(" = ");
            out.push_str(&quoted(value));
            out.push('\n');
        };
        set("url", &self.url);
        set("proto", protocols);
        set("proto-redir", protocols);
        for (n, v) in &self.headers {
            let token = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
            if n.is_empty() || !n.chars().all(token) || v.trim().is_empty() || v.chars().any(|c| c.is_control()) {
                return Err("a header can't be sent as it is".into()); // not which: it may be the key
            }
            set("header", &format!("{n}: {v}"));
        }
        if let Some(b) = &self.body {
            if b.contains('\0') {
                return Err("the text has a character that can't be sent".into());
            }
            set("data-raw", b);
        }
        let secs = format!("{:.1}", self.timeout.as_secs_f64().max(0.1));
        if streaming {
            set("connect-timeout", &secs);
            // nothing at all for this long: given up
            set("speed-limit", "1");
            set("speed-time", &format!("{}", self.timeout.as_secs().max(1)));
            out.push_str("include\nno-buffer\nsuppress-connect-headers\n");
        } else {
            set("max-time", &secs);
            set("max-filesize", &self.limit.to_string());
            set("write-out", "%{http_code}"); // three digits after the body
        }
        // a key must not follow to wherever another server points, nor a body be sent twice
        if !streaming && self.body.is_none() && !self.secret() {
            out.push_str("location\nmax-redirs = 10\n");
        }
        out.push_str("globoff\nsilent\n");
        Ok(out)
    }

    fn spawn(&self, streaming: bool) -> Result<Child, String> {
        let config = self.config(streaming)?;
        let mut child = crate::sys::quiet("curl")
            .args(["--config", "-"])
            .stdin(Stdio::piped()).stdout(Stdio::piped())
            .spawn().map_err(|e| format!("curl: {e}"))?;
        // curl reads all of it before it does anything, so this can't lock up; if curl ends
        // early, its exit code says why
        if let Some(mut i) = child.stdin.take() {
            let _ = i.write_all(config.as_bytes());
        }
        Ok(child)
    }

    fn failed(&self, what: &str) -> String {
        format!("{}: {what}", self.host())
    }

    /// curl's exit code in words. Its own messages are not passed on.
    fn exit(&self, code: Option<i32>) -> String {
        let what = match code {
            Some(5 | 6) => t("net.not_found"),
            Some(7) => t("net.no_connection"),
            Some(28) => t("net.slow"),
            Some(35 | 51 | 58 | 59 | 60 | 77 | 83 | 90 | 91) => t("net.insecure"),
            Some(47) => t("net.redirects"),
            Some(63) => t("net.large"),
            Some(c) => return self.failed(&tf("net.error", &[("code", &c.to_string())])),
            None => t("net.no_answer"),
        };
        self.failed(what)
    }

    /// Send it and wait for the answer. An answer such as 404 is not an Err.
    pub fn send(&self) -> Result<Response, String> {
        let mut child = self.spawn(false)?;
        let mut body = Vec::new();
        let max = self.limit as u64 + 4; // room to see that it is too large
        let read = child.stdout.take().map(|o| o.take(max).read_to_end(&mut body));
        if body.len() as u64 == max {
            stop(&mut child);
            return Err(self.exit(Some(63)));
        }
        let end = child.wait().map_err(|e| format!("curl: {e}"))?;
        if !end.success() || !matches!(read, Some(Ok(_))) {
            return Err(self.exit(end.code()));
        }
        let status = body.len().checked_sub(3)
            .and_then(|at| String::from_utf8(body.split_off(at)).ok()?.parse().ok())
            .ok_or_else(|| self.failed(t("net.no_answer")))?;
        Ok(Response { status, body })
    }

    /// Send it and hand over the answer line by line as it comes, until `line` returns
    /// false. When the answer is an error, no lines are handed over: it is all in the
    /// response's body, which is empty otherwise.
    pub fn send_streaming(&self, mut line: impl FnMut(&str) -> bool) -> Result<Response, String> {
        let mut child = self.spawn(true)?;
        let Some(out) = child.stdout.take() else { return Err(self.failed(t("net.no_answer"))) };
        let r = self.read_stream(BufReader::new(out), &mut line);
        match r {
            Ok(Some(resp)) => {
                // the end of the answer; curl knows whether it was the real one
                let end = child.wait().map_err(|e| format!("curl: {e}"))?;
                if end.success() { Ok(resp) } else { Err(self.exit(end.code())) }
            }
            Ok(None) => {
                stop(&mut child);
                Ok(Response { status: 200, body: Vec::new() })
            }
            Err(Some(msg)) => {
                stop(&mut child);
                Err(msg)
            }
            Err(None) => {
                let end = child.wait().map_err(|e| format!("curl: {e}"))?;
                Err(if end.success() { self.failed(t("net.no_answer")) } else { self.exit(end.code()) })
            }
        }
    }

    /// Ok(None): `line` wants no more. Err(None): it ended before the answer began.
    fn read_stream(&self, mut out: impl BufRead, line: &mut dyn FnMut(&str) -> bool) -> Result<Option<Response>, Option<String>> {
        let mut left = self.limit;
        let mut next = |buf: &mut Vec<u8>| -> Result<bool, Option<String>> {
            buf.clear();
            let n = (&mut out).take(left as u64 + 1).read_until(b'\n', buf).map_err(|_| None)?;
            left = left.checked_sub(n).ok_or_else(|| Some(self.exit(Some(63))))?;
            Ok(n > 0)
        };
        let mut buf = Vec::new();
        // the headers: "HTTP/2 200", lines, an empty line; "100 Continue" may come before
        let status = loop {
            if !next(&mut buf)? {
                return Err(None);
            }
            let first = String::from_utf8_lossy(&buf).into_owned();
            let status: u16 = first.split_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or(None)?;
            while !buf.iter().all(|b| b.is_ascii_whitespace()) {
                if !next(&mut buf)? {
                    return Err(None);
                }
            }
            if status >= 200 {
                break status;
            }
        };
        let mut resp = Response { status, body: Vec::new() };
        while next(&mut buf)? {
            if !resp.ok() {
                resp.body.extend_from_slice(&buf);
            } else if !line(String::from_utf8_lossy(&buf).trim_end_matches(['\n', '\r'])) {
                return Ok(None);
            }
        }
        Ok(Some(resp))
    }
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// A value in a curl configuration file.
fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// "name=value&..." for the end of an address.
#[allow(dead_code)] // first used by weather, phase 2
pub fn encode_query(pairs: &[(&str, &str)]) -> String {
    let enc = |s: &str| -> String {
        s.bytes().map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        }).collect()
    };
    pairs.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::{channel, Receiver};

    /// A web server for tests: answers each request with `answer`, passes on what it got.
    fn server(answer: impl Fn(&str, &mut TcpStream) + Send + 'static) -> (String, Receiver<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let (mut all, mut len) = (String::new(), 0);
                loop {
                    let mut l = String::new();
                    if r.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" {
                        break;
                    }
                    if let Some(n) = l.to_lowercase().strip_prefix("content-length:") {
                        len = n.trim().parse().unwrap();
                    }
                    all.push_str(&l);
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                all.push_str("\r\n");
                all.push_str(&String::from_utf8(body).unwrap());
                let _ = tx.send(all.clone());
                answer(&all, &mut s);
                // close the way web servers do: say that this was all, then wait for the other
                // side to hang up. Just dropping it can reach curl as a reset on Windows.
                let _ = s.shutdown(std::net::Shutdown::Write);
                let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = std::io::copy(&mut s, &mut std::io::sink());
            }
        });
        (url, rx)
    }

    fn reply(s: &mut TcpStream, status: &str, body: &str) {
        let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    }

    #[test]
    fn arrives_exactly() {
        let (url, got) = server(|_, s| reply(s, "200 OK", "answer 123"));
        let body = "{\"q\": \"a \\\"b\\\" \\\\ é😀 $HOME %s\",\n\r\t\"x\": \"@file\"}";
        let r = Request::post(&format!("{url}/a[1]{{b}}?x=%20\"y"), body.into())
            .header("Content-Type", "application/json").header("X-Note", "say \"hi\" \\ é").send().unwrap();
        assert_eq!((r.status, r.body.as_slice()), (200, &b"answer 123"[..]));
        let got = got.recv().unwrap();
        assert!(got.starts_with("POST /a[1]{b}?x=%20"), "{got}");
        assert!(got.contains("X-Note: say \"hi\" \\ é\r\n"), "{got}");
        assert!(got.contains("Content-Type: application/json\r\n"));
        assert_eq!(got.split_once("\r\n\r\n").unwrap().1, body);
        // a text that looks like a file name to curl is still just text
        Request::post(&url, "@/etc/hostname".into()).send().unwrap();
    }

    #[test]
    fn error_answers_are_answers() {
        let (url, _got) = server(|_, s| reply(s, "404 Not Found", "nothing"));
        let r = Request::get(&url).send().unwrap();
        assert_eq!((r.status, r.ok(), r.body.as_slice()), (404, false, &b"nothing"[..]));
    }

    #[test]
    fn a_key_does_not_follow_redirects() {
        let answer = |req: &str, s: &mut TcpStream| {
            if req.starts_with("GET /next") {
                reply(s, "200 OK", "moved here");
            } else {
                let _ = write!(s, "HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        };
        let (url, got) = server(answer);
        assert_eq!(Request::get(&url).send().unwrap().body, b"moved here");
        assert_eq!(got.try_iter().count(), 2);
        for h in ["Authorization", "x-api-key", "X-Goog-Api-Key"] {
            let r = Request::get(&url).header(h, "k").send().unwrap();
            assert_eq!(r.status, 302, "{h}");
            assert_eq!(got.try_iter().count(), 1, "{h}");
        }
    }

    #[test]
    fn too_large_is_refused() {
        // with the size announced, and without
        let (url, _g) = server(|_, s| reply(s, "200 OK", &"x".repeat(5000)));
        assert!(Request::get(&url).limit(4999).send().unwrap_err().contains("too large"));
        assert_eq!(Request::get(&url).limit(5000).send().unwrap().body.len(), 5000);
        let (url, _g) = server(|_, s| {
            let _ = write!(s, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{}", "x".repeat(5000));
        });
        assert!(Request::get(&url).limit(4000).send().unwrap_err().contains("too large"));
        assert!(Request::get(&url).limit(4000).send_streaming(|_| true).unwrap_err().contains("too large"));
    }

    #[test]
    fn lines_come_as_they_are_sent() {
        let (go, wait) = channel::<()>();
        let wait = std::sync::Mutex::new(wait);
        let (url, _g) = server(move |_, s| {
            let _ = write!(s, "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nConnection: close\r\n\r\ndata: one\r\n\r\n");
            let _ = s.flush();
            // the second part only goes out once the first has arrived
            if wait.lock().unwrap().recv_timeout(Duration::from_secs(10)).is_ok() {
                let _ = write!(s, "data: zwölf\nlast");
            }
        });
        let mut lines = Vec::new();
        let r = Request::post(&url, "{}".into()).send_streaming(|l| {
            if lines.is_empty() {
                go.send(()).unwrap();
            }
            lines.push(l.to_string());
            true
        }).unwrap();
        assert_eq!((r.status, r.body.len()), (200, 0));
        assert_eq!(lines, ["data: one", "", "data: zwölf", "last"]);
    }

    #[test]
    fn streaming_can_be_stopped_and_can_fail() {
        let (url, _g) = server(|req, s| {
            if req.starts_with("GET /bad") {
                reply(s, "401 Unauthorized", "{\n\"error\": 1}");
            } else {
                let _ = write!(s, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
                while writeln!(s, "more").is_ok() {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        });
        let mut n = 0;
        Request::get(&url).send_streaming(|_| { n += 1; n < 3 }).unwrap();
        assert_eq!(n, 3);
        let r = Request::get(&format!("{url}/bad")).send_streaming(|_| panic!("an error is not content")).unwrap();
        assert_eq!((r.status, r.body.as_slice()), (401, &b"{\n\"error\": 1}"[..]));
        // half an answer is not a whole one
        let (url, _g) = server(|_, s| {
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: 500\r\n\r\nhalf\n");
        });
        assert!(Request::get(&url).send_streaming(|_| true).is_err());
        assert!(Request::get(&url).send().is_err());
    }

    #[test]
    fn nothing_secret_in_errors_and_only_safe_requests() {
        let key = "sk-very-secret";
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let e = Request::get(&format!("http://{closed}/{key}")).header("x-api-key", key).send().unwrap_err();
        assert!(e.contains("could not connect") && e.starts_with("127.0.0.1") && !e.contains(key), "{e}");
        for bad in [format!("{key}\r\nEvil: 1"), format!("{key}\n"), String::new()] {
            let e = Request::get("https://example.com").header("x-api-key", &bad).send().unwrap_err();
            assert!(!e.contains(key), "{e}");
        }
        for url in ["http://example.com", "file:///etc/passwd", "https://", "example.com", "https://a.b/\nurl = x", "-K/etc/passwd"] {
            assert!(Request::get(url).config(false).is_err(), "{url}");
        }
        assert!(Request::get("https://example.com").header("@/etc/passwd", "x").config(false).is_err());
        assert!(Request::get("http://example.com/a.ics").allow_http().config(false).is_ok());
        assert_eq!(Request::get("https://user:pw@example.com:81/x@y").host(), "example.com:81");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_key_is_not_on_the_command_line() {
        let key = "sk-visible-to-nobody";
        let (go, wait) = channel::<()>();
        let wait = std::sync::Mutex::new(wait);
        let (url, got) = server(move |_, s| {
            let _ = wait.lock().unwrap().recv_timeout(Duration::from_secs(10));
            reply(s, "200 OK", "");
        });
        let port = url.rsplit(':').next().unwrap().to_string();
        let t = std::thread::spawn(move || Request::post(&url, format!("body {key}")).header("x-api-key", key).send());
        assert!(got.recv().unwrap().contains(key), "it did get to the server");
        // curl is waiting for its answer now: look at our child processes
        let me = std::process::id().to_string();
        let mut curls = 0;
        for p in std::fs::read_dir("/proc").unwrap().flatten() {
            let read = |f: &str| std::fs::read(p.path().join(f)).unwrap_or_default();
            let stat = String::from_utf8_lossy(&read("stat")).into_owned();
            let parent = stat.rsplit(')').next().and_then(|s| s.split_whitespace().nth(1).map(str::to_string));
            if parent.as_deref() == Some(&me) && stat.contains("(curl)") {
                curls += 1;
                for f in ["cmdline", "environ"] {
                    let text = String::from_utf8_lossy(&read(f)).into_owned();
                    assert!(!text.contains(key) && !text.contains(&port), "{f}: {text}");
                }
            }
        }
        assert!(curls >= 1);
        go.send(()).unwrap();
        assert_eq!(t.join().unwrap().unwrap().status, 200);
    }

    #[test]
    fn queries() {
        assert_eq!(encode_query(&[("name", "São Paulo & co"), ("n", "1")]), "name=S%C3%A3o%20Paulo%20%26%20co&n=1");
        assert_eq!(encode_query(&[]), "");
    }
}
