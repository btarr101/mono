use std::{
    io::{Read, Write},
    net::TcpListener,
};

fn main() {
    let unhealthy_marker = std::env::args_os().nth(1);
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind test plugin");
    let port = listener.local_addr().expect("read test plugin address").port();
    println!("CT_PLUGIN_READY 1 {port}");
    std::io::stdout().flush().expect("flush readiness line");

    for mut stream in listener.incoming().flatten() {
        let mut request = [0_u8; 512];
        let read = stream.read(&mut request).unwrap_or_default();
        let response = if request[..read].starts_with(b"GET /healthz ") {
            if unhealthy_marker
                .as_ref()
                .is_some_and(|path| std::path::Path::new(path).exists())
            {
                b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".as_slice()
            } else {
                b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".as_slice()
            }
        } else {
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".as_slice()
        };
        let _ = stream.write_all(response);
    }
}
