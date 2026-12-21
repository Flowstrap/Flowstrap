use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

// One bounded loopback fixture per route. Only tests can supply HTTP URLs.
pub(super) fn server(
    count: usize,
    reply: impl Fn(usize, &str, &mut TcpStream) + Send + 'static,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/file", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let task = thread::spawn(move || {
        let start = Instant::now();
        for i in 0..count {
            let mut conn = loop {
                if let Ok((conn, _)) = listener.accept() {
                    break conn;
                }
                assert!(start.elapsed() < Duration::from_secs(12), "missing request");
                thread::sleep(Duration::from_millis(2));
            };
            conn.set_nonblocking(false).unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let headers = BufReader::new(&conn)
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
                .to_ascii_lowercase();
            assert!(!headers.contains("authorization:") && !headers.contains("cookie:"));
            reply(i, &headers, &mut conn);
        }
    });
    (url, task)
}

pub(super) fn full(conn: &mut TcpStream, data: &[u8]) {
    write!(
        conn,
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        data.len()
    )
    .unwrap();
    let _ = conn.write_all(data);
}
