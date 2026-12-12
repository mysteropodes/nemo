//! The Rive Editor MCP transport against a scripted local server (#2357).
//! Run with `cargo test native_object_rive`.
use super::HttpTransport;
use native_engine::export_job::{RiveMcpTransport, RIVE_EDITOR_MCP_URL};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread::JoinHandle;

/// One received request: its lower-cased header lines and its body.
type Received = (String, Vec<String>, Vec<u8>);

/// Answers one connection per scripted response, then returns what it received.
fn server(responses: Vec<&'static str>) -> (String, JoinHandle<Vec<Received>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/mcp", listener.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let mut received = vec![];
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            reader.read_line(&mut request_line).unwrap();
            let mut headers = vec![];
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim_end().to_ascii_lowercase();
                if line.is_empty() {
                    break;
                }
                headers.push(line);
            }
            let length = headers
                .iter()
                .find_map(|line| line.strip_prefix("content-length: "))
                .map_or(0, |length| length.parse::<usize>().unwrap());
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            stream.write_all(response.as_bytes()).unwrap();
            received.push((request_line.trim_end().to_owned(), headers, body));
        }
        received
    });
    (endpoint, handle)
}
const JSON_ANSWER: &str = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 36\r\nconnection: close\r\n\r\n{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}";
const ACCEPTED: &str = "HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
const UNAVAILABLE: &str =
    "HTTP/1.1 503 Service Unavailable\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";

#[test]
fn native_object_rive_transport_posts_to_the_fixed_local_endpoint_only() {
    assert_eq!(HttpTransport::new().unwrap().endpoint, RIVE_EDITOR_MCP_URL);
    assert_eq!(RIVE_EDITOR_MCP_URL, "http://127.0.0.1:9791/mcp");
}

#[test]
fn native_object_rive_transport_sends_the_baseline_request_and_reads_its_answers() {
    let (endpoint, server) = server(vec![JSON_ANSWER, ACCEPTED, UNAVAILABLE]);
    let mut transport = HttpTransport::at(endpoint).unwrap();
    let body = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}});
    let answer = transport.post(&body).unwrap();
    assert_eq!(answer, Some(json!({"jsonrpc":"2.0","id":1,"result":{}})));
    let notice = json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}});
    assert_eq!(transport.post(&notice).unwrap(), None, "202 has no JSON");
    let refused = transport.post(&body).unwrap_err();
    assert_eq!(refused, "Rive MCP unavailable (HTTP 503)");

    let received = server.join().unwrap();
    assert_eq!(received.len(), 3);
    for ((line, headers, sent), expected) in received.iter().zip([&body, &notice, &body]) {
        assert_eq!(line, "POST /mcp HTTP/1.1");
        assert!(headers.contains(&"content-type: application/json".to_owned()));
        assert!(headers.contains(&"accept: application/json, text/event-stream".to_owned()));
        assert_eq!(&serde_json::from_slice::<Value>(sent).unwrap(), expected);
    }
}

#[test]
fn native_object_rive_transport_names_an_editor_that_is_not_running() {
    // A port that was bound and released: nothing listens on it.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/mcp", closed.local_addr().unwrap());
    drop(closed);
    let mut transport = HttpTransport::at(endpoint).unwrap();
    let refused = transport.post(&json!({})).unwrap_err();
    assert!(refused.starts_with("Rive MCP unavailable: "), "{refused}");
}
