use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
};

fn main() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind test plugin");
    let port = listener.local_addr().expect("read test plugin address").port();
    println!("CT_PLUGIN_READY 1 {port}");
    std::io::stdout().flush().expect("flush readiness line");

    for incoming in listener.incoming() {
        let Ok(stream) = incoming else {
            continue;
        };
        let mut request = BufReader::new(stream);
        let mut request_line = String::new();
        if request.read_line(&mut request_line).is_err() {
            continue;
        }

        let mut content_length = 0;
        let mut header = String::new();
        loop {
            header.clear();
            if request.read_line(&mut header).is_err() || header == "\r\n" || header.is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                content_length = value.trim().parse::<usize>().unwrap_or_default();
            }
        }
        let mut body = vec![0; content_length];
        if request.read_exact(&mut body).is_err() {
            continue;
        }

        let response = if request_line.starts_with("GET /healthz ") {
            (200, b"ok".as_slice())
        } else if request_line.starts_with("GET /api/mcp/tools ") {
            (
                200,
                br#"{"tools":[{"name":"message_board__create_post","description":"Create a post","input_schema":{"type":"object","properties":{"author":{"type":"string"},"title":{"type":"string"},"body":{"type":"string"}},"required":["author","title","body"]}}]}"#.as_slice(),
            )
        } else if request_line.starts_with("POST /api/mcp/call ") {
            (200, br#"{"result":{"ok":true},"error":null}"#.as_slice())
        } else {
            (404, b"not found".as_slice())
        };
        let status = match response.0 {
            200 => "200 OK",
            _ => "404 Not Found",
        };
        let mut stream = request.into_inner();
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            response.1.len()
        );
        let _ = stream.write_all(response.1);
    }
}
