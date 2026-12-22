use std::process::Command;

#[test]
fn conflicting_store_flags_are_rejected() {
    let output = Command::new(env!("CARGO_BIN_EXE_agent-knights-simulator"))
        .args([
            "server",
            "--database-url",
            "postgresql://localhost/agent_knights",
            "--store-path",
            "data/should-not-open.sqlite3",
            "--signing-secret",
            "test-secret",
        ])
        .output()
        .expect("run agent-knights-simulator");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--database-url and --store-path cannot both be set"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn oversized_timeouts_are_rejected() {
    let output = Command::new(env!("CARGO_BIN_EXE_agent-knights-simulator"))
        .args(["server", "--message-timeout-ms", "18446744073709551615"])
        .output()
        .expect("run agent-knights-simulator");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("AGENT_KNIGHTS_MESSAGE_TIMEOUT_MS is too large"),
        "unexpected stderr: {stderr}"
    );
}
