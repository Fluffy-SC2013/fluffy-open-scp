//! Loopback-only CityBox read milestone using generated fixtures.
//! Run with no arguments for the smoke check, or `--serve` to keep serving.

use openscp_sdk::{
    protocol::citybox::decode_state_body,
    save::{Limits, Save, Snapshot},
};
use sc_properties::region_state::{RegionState, StateMap, write_state_gzip};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const BODY_LIMIT: usize = 1 << 20;
const HEADER_LIMIT: u64 = 8192;
const MEDIA_TYPE: &str = "application/simcity-box";
const ROUTES: [&str; 3] = [
    "/simcity/box/41?active=true",
    "/simcity/box/42",
    "/simcity/box/42/state",
];

struct City {
    state: Vec<u8>,
    full: Vec<u8>,
}

impl City {
    fn synthetic(environment: u32) -> Result<Self> {
        let state = write_state_gzip(&RegionState {
            version: 20,
            environment,
            maps: vec![StateMap {
                id: 1,
                size: 2,
                values: vec![1, 2, 3, 4],
            }],
            curves: vec![],
            units: vec![],
        })?;
        let mut full = state.clone();
        full.extend([0x69; 16]);
        full.extend(4u32.to_be_bytes());
        full.extend(0x1_0000_0001u64.to_be_bytes());
        for count in [0u32; 5] {
            full.extend(count.to_be_bytes());
        }
        full.extend([0x96; 16]);
        Ok(Self { state, full })
    }
}

struct Fixtures {
    own: City,
    visit: City,
}

impl Fixtures {
    fn payload(&self, route: &str) -> Option<&[u8]> {
        match route {
            "/simcity/box/41" | "/simcity/box/41?active=true" => Some(&self.own.full),
            "/simcity/box/41/state" => Some(&self.own.state),
            "/simcity/box/42" => Some(&self.visit.full),
            "/simcity/box/42/state" => Some(&self.visit.state),
            _ => None,
        }
    }
}

fn respond(mut socket: TcpStream, fixtures: &Fixtures) -> io::Result<()> {
    let timeout = Some(Duration::from_secs(3));
    socket.set_read_timeout(timeout)?;
    socket.set_write_timeout(timeout)?;
    let mut input = BufReader::new((&socket).take(HEADER_LIMIT));
    let mut line = String::new();
    input.read_line(&mut line)?;
    let mut headers_complete = false;
    loop {
        let mut header = Vec::new();
        if input.read_until(b'\n', &mut header)? == 0 {
            break;
        }
        if header == b"\r\n" {
            headers_complete = true;
            break;
        }
    }
    let (status, media, body) = match line
        .trim_end_matches("\r\n")
        .split(' ')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["GET", path, "HTTP/1.1"] if headers_complete => match fixtures.payload(path) {
            Some(body) => ("200 OK", MEDIA_TYPE, body),
            None => ("404 Not Found", "text/plain", &[][..]),
        },
        [_, _, "HTTP/1.1"] if headers_complete => ("405 Method Not Allowed", "text/plain", &[][..]),
        _ => ("400 Bad Request", "text/plain", &[][..]),
    };
    write!(
        socket,
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: {media}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )?;
    socket.write_all(body)
}

fn request(addr: SocketAddr, method: &str, path: &str, status: &str) -> Result<Vec<u8>> {
    let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    write!(
        socket,
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )?;
    let mut bytes = Vec::new();
    socket
        .take((BODY_LIMIT + HEADER_LIMIT as usize + 1) as u64)
        .read_to_end(&mut bytes)?;
    let boundary = bytes
        .windows(4)
        .position(|part| part == b"\r\n\r\n")
        .ok_or("missing response boundary")?;
    let header = std::str::from_utf8(&bytes[..boundary])?;
    let payload = &bytes[boundary + 4..];
    assert!(
        header.starts_with(&format!("HTTP/1.1 {status}\r\n")),
        "{header}"
    );
    assert!(
        header
            .lines()
            .any(|line| line == format!("Content-Length: {}", payload.len()))
    );
    if status == "200 OK" {
        assert!(
            header
                .lines()
                .any(|line| line == format!("Content-Type: {MEDIA_TYPE}"))
        );
    }
    Ok(payload.to_vec())
}

fn smoke(listener: TcpListener, fixtures: Fixtures) -> Result<()> {
    let addr = listener.local_addr()?;
    let worker = std::thread::spawn(move || -> io::Result<()> {
        for _ in 0..6 {
            let (socket, _) = listener.accept()?;
            respond(socket, &fixtures)?;
        }
        Ok(())
    });
    let own = request(addr, "GET", ROUTES[0], "200 OK")?;
    let (visiting, state) = std::thread::scope(|scope| -> Result<_> {
        let full = scope
            .spawn(|| request(addr, "GET", ROUTES[1], "200 OK").map_err(|error| error.to_string()));
        let state = request(addr, "GET", ROUTES[2], "200 OK")?;
        Ok((full.join().map_err(|_| "visit request panicked")??, state))
    })?;
    let returned = request(addr, "GET", ROUTES[0], "200 OK")?;
    assert!(request(addr, "GET", "/simcity/box/999/state", "404 Not Found")?.is_empty());
    assert!(request(addr, "PUT", ROUTES[0], "405 Method Not Allowed")?.is_empty());
    worker.join().map_err(|_| "mock worker panicked")??;

    assert_eq!(returned, own);
    let fixtures = [(own.as_slice(), 41), (visiting.as_slice(), 42)];
    for (body, environment) in fixtures {
        let reply = decode_state_body(body, BODY_LIMIT, BODY_LIMIT)?;
        assert_eq!([reply.gzip_state, reply.tail].concat(), body);
        assert_eq!(reply.tail.len(), 64);
        assert_eq!(&reply.tail[20..28], &0x1_0000_0001u64.to_be_bytes());
        let snapshot = Snapshot::parse(&reply.decoded_state, Limits::default())?;
        assert_eq!(snapshot.header.environment, environment);
        assert!(snapshot.maps[0].values().eq([1, 2, 3, 4]));
        if environment == 42 {
            assert_eq!(reply.gzip_state, state);
        }
    }
    let visit_state = Save::parse(&state, Limits::default())?;
    assert_eq!(visit_state.inspect()?.header.environment, 42);
    println!("PASS: own city -> visit -> return; CityBox SDK and save checks; HTTP 404/405");
    Ok(())
}

fn main() -> Result<()> {
    let fixtures = Fixtures {
        own: City::synthetic(41)?,
        visit: City::synthetic(42)?,
    };
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => smoke(listener, fixtures),
        [flag] if flag == "--serve" => {
            println!("http://{}", listener.local_addr()?);
            for client in listener.incoming() {
                if let Err(error) = client.and_then(|stream| respond(stream, &fixtures)) {
                    eprintln!("request failed: {error}");
                }
            }
            Ok(())
        }
        _ => Err("usage: citybox_read_milestone [--serve]".into()),
    }
}
