mod common;

use common::McpClient;
use serde_json::json;

#[test]
fn mcp_stdio_server_lists_tools_answers_calls_and_exits_on_stdin_close() {
    let mut client = McpClient::start();
    client.initialize();

    let tools = client.request("tools/list", Some(json!({})));
    let mut tool_names: Vec<String> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect();
    tool_names.sort();
    let expected = vec![
        "create_game",
        "get_game",
        "get_game_actions",
        "get_game_history",
        "get_game_messages",
        "get_game_state",
        "get_game_updates",
        "get_thoughts",
        "list_games",
        "pass_game_message_priority",
        "record_thought",
        "send_game_message",
        "submit_game_action",
    ];
    assert_eq!(tool_names, expected);

    let games = client.call("list_games", json!({}));
    assert_eq!(games["total"], 0);
    assert!(games["games"].as_array().unwrap().is_empty());

    let status = client.close_and_wait();
    assert!(status.success(), "server exited with {status}");
}
