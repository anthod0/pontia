use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

fn worker(home: &std::path::Path) -> std::process::Child {
    Command::new(env!("CARGO_BIN_EXE_pontiad"))
        .arg("--embed-worker")
        .env("PONTIA_HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
}

fn send(child: &mut std::process::Child, request: Value) {
    let input = child.stdin.as_mut().unwrap();
    let bytes = serde_json::to_vec(&request).unwrap();
    input
        .write_all(&(bytes.len() as u32).to_be_bytes())
        .unwrap();
    input.write_all(&bytes).unwrap();
}

fn receive(child: &mut std::process::Child) -> Value {
    let output = child.stdout.as_mut().unwrap();
    let mut len = [0; 4];
    output.read_exact(&mut len).unwrap();
    let mut bytes = vec![0; u32::from_be_bytes(len) as usize];
    output.read_exact(&mut bytes).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn eof_and_missing_assets_do_not_start_daemon_or_download() {
    let home = tempfile::tempdir().unwrap();
    let mut child = worker(home.path());
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
    let mut child = worker(home.path());
    send(&mut child, json!({"Query":"query"}));
    assert!(!child.wait().unwrap().success());
    assert_eq!(home.path().read_dir().unwrap().count(), 0);
}

#[test]
#[ignore = "requires RELEASE_PUBLIC_KEY at build time and signed assets in EMBED_TEST_HOME"]
fn signed_worker_encodes_and_exits_after_last_request() {
    let home = std::env::var_os("EMBED_TEST_HOME").unwrap();
    let mut child = worker(std::path::Path::new(&home));
    send(&mut child, json!({"Query":"本地语义搜索"}));
    let query = receive(&mut child);
    assert_eq!(query["Query"].as_array().unwrap().len(), pontia_memory::DIM);
    std::thread::sleep(Duration::from_secs(2));
    send(
        &mut child,
        json!({"Documents":["本地语义搜索","第二条记忆"]}),
    );
    let doc = receive(&mut child);
    for index in 0..2 {
        let chunk = &doc["Batch"]["vectors"][index];
        assert_eq!(chunk[0], index);
        assert_eq!(
            chunk[1].as_array().unwrap().len(),
            pontia_memory::VECTOR_BYTES
        );
    }
    let last = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            assert!(last.elapsed() >= Duration::from_secs(59));
            break;
        }
        if last.elapsed() > Duration::from_secs(65) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("worker exceeded idle deadline");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
