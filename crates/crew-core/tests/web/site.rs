//! A synthetic, loopback-only changing document. Contains no login or external resources.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct State {
    /// `path` to status, content type and body.
    pub routes: Mutex<HashMap<String, (u16, &'static str, String)>>,
    /// Path and lowercase headers of every request.
    pub requests: Mutex<Vec<(String, String)>>,
    pub note: Mutex<String>,
    pub status: Mutex<u16>,
    pub entered: AtomicBool,
    pub released: AtomicBool,
}

pub struct Site {
    pub origin: String,
    pub state: Arc<State>,
}

fn answer(state: &State, mut stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let path = first.split(' ').nth(1).unwrap_or("").to_string();
    let mut headers = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        headers.push_str(&line.to_lowercase());
    }
    state.requests.lock().unwrap().push((path.clone(), headers));
    if path.starts_with("/slow") {
        state.entered.store(true, Ordering::SeqCst);
        let limit = Instant::now() + Duration::from_secs(5);
        while !state.released.load(Ordering::SeqCst) && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let known = state.routes.lock().unwrap().get(&path).cloned();
    let mut extra = "";
    let (code, mime, body) = known.unwrap_or_else(|| {
        let code = match path.as_str() {
            "/down" => 503,
            "/redirect" => 302,
            _ => *state.status.lock().unwrap(),
        };
        if code == 302 {
            extra = "Location: /not-followed\r\n";
        }
        let note = state.note.lock().unwrap().clone();
        let text = if path == "/second" { "A second page about ferns.".into() } else { note };
        let markup = format!(
            "<html lang=\"en\"><head><title>Trail guide</title><meta name=\"description\" content=\"Day trips\">\
             <meta name=\"viewport\" content=\"width=device-width\"></head><body><h1>Local bulletin</h1><p>{text}</p>\
             <img alt=\"Map\"><a href=\"/second\">More</a><a href=\"/other#heading\">Another</a>\
             <a href=\"/private?x=1\">Query</a><a href=\"https://example.invalid/\">Elsewhere</a>\
             <script>ignoredPrint()</script><style>body{{background:red}}</style></body></html>"
        );
        (code, "text/html; charset=UTF-8", markup)
    });
    let head = format!(
        "HTTP/1.1 {code} X\r\nContent-Type: {mime}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body.as_bytes())
}

impl Site {
    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(State {
            note: Mutex::new("Ridge opens on Thursday.".into()),
            status: Mutex::new(200),
            ..State::default()
        });
        let served = state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let state = served.clone();
                std::thread::spawn(move || answer(&state, stream));
            }
        });
        let site = Self { origin, state };
        site.route("/robots.txt", 404, "text/plain", "");
        site
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.origin)
    }

    pub fn route(&self, path: &str, code: u16, mime: &'static str, body: &str) {
        self.state.routes.lock().unwrap().insert(path.into(), (code, mime, body.into()));
    }

    pub fn html(&self, path: &str, body: &str) {
        self.route(path, 200, "text/html", body);
    }

    pub fn note(&self, note: &str) {
        *self.state.note.lock().unwrap() = note.into();
    }

    pub fn status(&self, status: u16) {
        *self.state.status.lock().unwrap() = status;
    }

    pub fn paths(&self) -> Vec<String> {
        self.state.requests.lock().unwrap().iter().map(|(path, _)| path.clone()).collect()
    }

    pub fn count(&self) -> usize {
        self.state.requests.lock().unwrap().len()
    }

    pub fn clear(&self) {
        self.state.requests.lock().unwrap().clear();
    }

    pub fn wait_for_slow(&self) {
        let limit = Instant::now() + Duration::from_secs(5);
        while !self.state.entered.load(Ordering::SeqCst) {
            assert!(Instant::now() < limit, "the slow page was never asked for");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn release(&self) {
        self.state.released.store(true, Ordering::SeqCst);
    }

    /// A small linked guide with every kind of page a reader must treat differently.
    pub fn guide(&self) {
        let links = |addresses: &[&str]| -> String {
            addresses.iter().map(|url| format!("<a href=\"{url}\">Read</a>")).collect()
        };
        self.route("/robots.txt", 200, "text/plain", "User-agent: *\nDisallow: /hidden\nCrawl-delay: 1");
        let home = links(&[
            "/fern", "/fern#prices", "/hidden", "/down", "/locked", "/redirect", "/account", "/search?q=a",
            "https://other.invalid/",
        ]);
        self.html("/", &format!("<title>Field guide</title><h1>Day trips</h1><p>Visit the west trail.</p>{home}<a rel=\"nofollow\" href=\"/no\">No</a>"));
        self.html("/fern", &format!("<title>Fern path</title><p>The grove is green.</p>{}", links(&["/", "/lake"])));
        self.html("/hidden", "This is excluded.");
        self.html("/locked", &format!("<meta name=\"robots\" content=\"noindex\"><p>Excluded.</p>{}", links(&["/hidden-child"])));
        self.html("/lake", &format!("<meta name=\"robots\" content=\"nofollow\"><title>Lake</title><p>Open daily.</p>{}", links(&["/wildlife"])));
    }
}
