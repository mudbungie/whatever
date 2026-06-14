//! End-to-end coverage of the `lm` binary: the env/stdio glue in `main` plus the
//! real `UreqTransport`, driven against a one-shot mock server.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::thread;

use styx_proto::{write_request, Block, Message, Request, RequestMeta, Role};

fn mock(status_line: &str, body: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let response = format!(
        "HTTP/1.1 {status_line}\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        body
    );
    thread::spawn(move || {
        if let Ok((mut sock, _)) = listener.accept() {
            let mut buf = [0u8; 8192];
            let _ = sock.read(&mut buf);
            let _ = sock.write_all(response.as_bytes());
        }
    });
    format!("http://{addr}")
}

fn request_bytes() -> Vec<u8> {
    let request = Request {
        meta: RequestMeta {
            provider: "anthropic".to_string(),
            model: "claude-opus-4-8".to_string(),
            max_tokens: 16,
            temperature: None,
            system: None,
            tools: Vec::new(),
        },
        messages: vec![Message {
            role: Role::User,
            blocks: vec![Block::Text("hi".to_string())],
        }],
    };
    let mut buf = Vec::new();
    write_request(&mut buf, &request).unwrap();
    buf
}

fn run_lm(extra_env: &[(&str, &str)], stdin: &[u8]) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lm"));
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn end_to_end_translates_a_stream() {
    let base = mock(
        "200 OK",
        "data: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-opus-4-8\",\"usage\":{\"input_tokens\":3}}}\n\n\
         data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}\n\n\
         data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":2}}\n\n\
         data: {\"type\":\"message_stop\"}\n\n",
    );
    let output = run_lm(
        &[("ANTHROPIC_API_KEY", "test"), ("ANTHROPIC_BASE_URL", &base)],
        &request_bytes(),
    );
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("\"type\":\"message_start\""));
    assert!(stdout.contains("\"type\":\"text_delta\""));
    assert!(stdout.contains("\"type\":\"message_stop\""));
}

#[test]
fn missing_api_key_fails_cleanly() {
    // ANTHROPIC_API_KEY is absent from the environment; only the base URL is set.
    let output = run_lm(
        &[("ANTHROPIC_BASE_URL", "http://127.0.0.1:9")],
        &request_bytes(),
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("ANTHROPIC_API_KEY"));
}
