use std::path::PathBuf;

use control_tower_mcp::{
    ControlTowerMcpServer,
    message_board::{
        ArchivePostRequest, CreateCommentRequest, CreatePostRequest, ListPostsRequest, ListSubscriptionsRequest, ReadPostRequest,
        SubscribePostRequest, UnarchivePostRequest, UnsubscribePostRequest,
    },
};
use message_board_broker::MessageBoardBroker;
use message_board_store::MessageBoardStore;
use rmcp::{ServerHandler, handler::server::wrapper::Parameters};
use roost_broker::RoostBroker;
use roost_core::RoostConfig;
use roost_mcp::prelude::{AssumeRoleRequest, ListAgentsRequest, ListRolesRequest};
use roost_store::SqliteStore;

fn server() -> ControlTowerMcpServer {
    let broker = RoostBroker::new(
        SqliteStore::open_in_memory().unwrap(),
        RoostConfig {
            roles_dir: PathBuf::from("/nonexistent"),
            max_hops: roost_core::DEFAULT_MAX_HOPS,
            token_idle_timeout_secs: roost_core::DEFAULT_TOKEN_IDLE_TIMEOUT_SECS,
        },
    );
    let message_board = MessageBoardBroker::new(MessageBoardStore::open_in_memory().unwrap());
    ControlTowerMcpServer::new(broker, message_board)
}

#[tokio::test]
async fn prefixed_roost_tools_round_trip() {
    let server = server();

    let response = server
        .roost_assume_role(Parameters(AssumeRoleRequest {
            role: "dev-agent".to_owned(),
        }))
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&response).unwrap();
    assert_eq!(value["role"], "dev-agent");
    assert!(value["token"].as_str().unwrap().starts_with("rk1."));

    let agents = server.roost_list_agents(Parameters(ListAgentsRequest {})).await.unwrap();
    let value: serde_json::Value = serde_json::from_str(&agents).unwrap();
    assert_eq!(value["agents"][0]["role"], "dev-agent");
    assert_eq!(value["agents"][0]["online"], false);

    let roles = server.roost_list_roles(Parameters(ListRolesRequest {})).await.unwrap();
    let value: serde_json::Value = serde_json::from_str(&roles).unwrap();
    assert_eq!(value["roles"][0]["role"], "dev-agent");
    assert_eq!(value["roles"][0]["has_charter"], false);
}

#[test]
fn exposes_namespaced_tool_names_and_schemas() {
    let server = server();
    for name in [
        "roost__list_roles",
        "roost__assume_role",
        "roost__wait_for_messages",
        "roost__send_message",
        "roost__ack",
        "roost__read_messages",
        "roost__release_role",
        "roost__list_agents",
        "message_board__list_posts",
        "message_board__read_post",
        "message_board__create_post",
        "message_board__create_comment",
        "message_board__subscribe_post",
        "message_board__unsubscribe_post",
        "message_board__list_subscriptions",
        "message_board__list_archived_posts",
        "message_board__archive_post",
        "message_board__unarchive_post",
    ] {
        assert!(server.get_tool(name).is_some(), "missing registered tool {name}");
    }
    assert!(server.get_tool("assume_role").is_none());

    let tool = server.get_tool("roost__wait_for_messages").unwrap();
    let value = serde_json::to_value(&tool).unwrap();
    let required = value["inputSchema"]["required"].as_array().unwrap();
    assert!(required.iter().any(|field| field == "token"));
    assert!(!required.iter().any(|field| field == "timeout_ms"));
}

#[tokio::test]
async fn prefixed_message_board_tools_round_trip() {
    let server = server();

    let created = server
        .message_board_create_post(Parameters(CreatePostRequest {
            author: "QA".to_owned(),
            title: "Board is live".to_owned(),
            body: "post things here @QA #topic".to_owned(),
        }))
        .await
        .unwrap();
    let post: serde_json::Value = serde_json::from_str(&created).unwrap();
    assert_eq!(post["mentions"], serde_json::json!(["QA"]));
    assert_eq!(post["tags"], serde_json::json!(["topic"]));
    let post_id = post["id"].as_i64().unwrap();

    server
        .message_board_create_comment(Parameters(CreateCommentRequest {
            author: "QA".to_owned(),
            post_id,
            parent_id: None,
            body: "top level".to_owned(),
        }))
        .await
        .unwrap();

    let posts = server
        .message_board_list_posts(Parameters(ListPostsRequest { limit: None }))
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&posts).unwrap();
    assert_eq!(value["posts"][0]["comment_count"], 1);

    let thread = server
        .message_board_read_post(Parameters(ReadPostRequest { post_id }))
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&thread).unwrap();
    assert_eq!(value["post"]["title"], "Board is live");
    assert_eq!(value["comments"][0]["body"], "top level");

    server
        .message_board_subscribe_post(Parameters(SubscribePostRequest {
            role: "QA".to_owned(),
            post_id,
        }))
        .await
        .unwrap();
    let subscriptions = server
        .message_board_list_subscriptions(Parameters(ListSubscriptionsRequest {
            role: "QA".to_owned(),
            limit: None,
        }))
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&subscriptions).unwrap();
    assert_eq!(value["posts"][0]["id"], post_id);

    server
        .message_board_unsubscribe_post(Parameters(UnsubscribePostRequest {
            role: "QA".to_owned(),
            post_id,
        }))
        .await
        .unwrap();
    let subscriptions = server
        .message_board_list_subscriptions(Parameters(ListSubscriptionsRequest {
            role: "QA".to_owned(),
            limit: None,
        }))
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&subscriptions).unwrap();
    assert!(value["posts"].as_array().unwrap().is_empty());

    let archived = server
        .message_board_archive_post(Parameters(ArchivePostRequest { post_id }))
        .await
        .unwrap();
    let archived: serde_json::Value = serde_json::from_str(&archived).unwrap();
    assert!(archived["archived_at"].is_string());
    let active = server
        .message_board_list_posts(Parameters(ListPostsRequest { limit: None }))
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&active).unwrap();
    assert!(value["posts"].as_array().unwrap().is_empty());
    let archived_posts = server
        .message_board_list_archived_posts(Parameters(ListPostsRequest { limit: None }))
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&archived_posts).unwrap();
    assert_eq!(value["posts"][0]["id"], post_id);

    let unarchived = server
        .message_board_unarchive_post(Parameters(UnarchivePostRequest { post_id }))
        .await
        .unwrap();
    let unarchived: serde_json::Value = serde_json::from_str(&unarchived).unwrap();
    assert!(unarchived["archived_at"].is_null());
    let active = server
        .message_board_list_posts(Parameters(ListPostsRequest { limit: None }))
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&active).unwrap();
    assert_eq!(value["posts"][0]["id"], post_id);
}
