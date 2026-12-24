use std::{
    io::{Read, Write},
    net::TcpListener,
};

use serde_json::{Value, json};

fn main() {
    let unhealthy_marker = std::env::args_os().nth(1);
    let plugin_token = std::env::var("CONTROL_TOWER_PLUGIN_TOKEN").expect("injected plugin token");
    let expected_authorization = format!("Bearer {plugin_token}");
    let plugin_namespace = format!(
        "{}__",
        std::env::var("CONTROL_TOWER_PLUGIN_ID")
            .expect("injected plugin id")
            .replace('-', "_")
    );
    if let Some(path) = std::env::var_os("CT_TEST_BRIDGE_INFO_PATH") {
        let bridge = json!({
            "url": std::env::var("CONTROL_TOWER_PLUGIN_BRIDGE_URL").unwrap(),
            "id": std::env::var("CONTROL_TOWER_PLUGIN_ID").unwrap(),
            "token": std::env::var("CONTROL_TOWER_PLUGIN_TOKEN").unwrap(),
        });
        std::fs::write(path, serde_json::to_vec(&bridge).unwrap()).unwrap();
    }

    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind test plugin");
    let port = listener.local_addr().expect("read test plugin address").port();
    println!("CT_PLUGIN_READY 1 {port}");
    std::io::stdout().flush().expect("flush readiness line");

    for mut stream in listener.incoming().flatten() {
        let request = read_request(&mut stream);
        let response = if request.starts_with(b"GET /healthz ") {
            if unhealthy_marker
                .as_ref()
                .is_some_and(|path| std::path::Path::new(path).exists())
            {
                b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            } else {
                b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_vec()
            }
        } else if request.starts_with(b"GET /api/mcp/tools ") {
            let body = serde_json::to_vec(&json!({
                "tools": [{
                    "name": format!("{plugin_namespace}echo"),
                    "description": "Echo the supplied message.",
                    "input_schema": {
                        "type": "object",
                        "properties": { "message": { "type": "string" } },
                        "required": ["message"]
                    }
                }]
            }))
            .unwrap();
            let mut response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .into_bytes();
            response.extend_from_slice(&body);
            response
        } else if request.starts_with(b"POST /api/plugin/invoke ") {
            let header_end = request.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
            let headers = std::str::from_utf8(&request[..header_end]).unwrap();
            let authorization = headers.lines().find_map(|line| {
                line.split_once(':')
                    .filter(|(name, _)| name.eq_ignore_ascii_case("authorization"))
                    .map(|(_, value)| value.trim())
            });
            if authorization != Some(expected_authorization.as_str()) {
                b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            } else {
                let body_start = header_end + 4;
                let call: Value = serde_json::from_slice(&request[body_start..]).unwrap();
                let body = serde_json::to_vec(&json!({ "result": call["input"], "error": null })).unwrap();
                let mut response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .into_bytes();
                response.extend_from_slice(&body);
                response
            }
        } else {
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
        };
        let _ = stream.write_all(&response);
    }
}

fn read_request(stream: &mut std::net::TcpStream) -> Vec<u8> {
    let mut request = Vec::new();
    let mut buffer = [0_u8; 4096];
    loop {
        let read = stream.read(&mut buffer).unwrap_or_default();
        if read == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..read]);
        if let Some(header_end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
            let headers = std::str::from_utf8(&request[..header_end]).unwrap();
            let content_length = headers
                .lines()
                .find_map(|line| {
                    line.split_once(':')
                        .filter(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                        .map(|(_, value)| value.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if request.len() >= header_end + 4 + content_length {
                return request;
            }
        }
    }
    request
}
