use control_tower_message_board::{BoardAlert, notify_mentions, notify_subscribers};
use message_board_broker::prelude::*;
use rmcp::{
    ServerHandler,
    handler::server::wrapper::Parameters,
    model::{Implementation, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
};
use roost_broker::prelude::*;
use roost_mcp::prelude::*;
use serde::Serialize;

use crate::message_board::*;

const SERVER_INSTRUCTIONS: &str = include_str!("../prompts/server-instructions.md");

#[derive(Clone)]
pub struct ControlTowerMcpServer {
    roost: RoostBroker,
    message_board: MessageBoardBroker,
}

fn to_json<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| format!("encode response: {error}"))
}

#[tool_router]
impl ControlTowerMcpServer {
    pub fn new(roost: RoostBroker, message_board: MessageBoardBroker) -> Self { Self { roost, message_board } }

    #[tool(
        name = "roost__assume_role",
        description = "[roost] Claim or take over a role. Revokes the previous host's token (its parked wait returns revoked and its unacked mail is requeued). Returns a token and the role charter. Call roost__list_roles first and confirm the exact human-provided role name so a typo doesn't create a new role."
    )]
    pub async fn roost_assume_role(&self, Parameters(request): Parameters<AssumeRoleRequest>) -> Result<String, String> {
        let result = self.roost.assume_role(&request.role).map_err(|error| error.to_string())?;
        to_json(&AssumeRoleResponse::from(result))
    }

    #[tool(
        name = "roost__wait_for_messages",
        description = "[roost] Sleep until mail arrives for this role. Blocks server-side; returns the unread batch and marks it claimed. timeout_ms omitted or 0 waits indefinitely. Ack and re-call after handling the batch."
    )]
    pub async fn roost_wait_for_messages(
        &self,
        Parameters(request): Parameters<WaitForMessagesRequest>,
    ) -> Result<String, String> {
        let outcome = self
            .roost
            .wait_for_messages(&request.token, request.timeout_ms)
            .await
            .map_err(|error| error.to_string())?;
        to_json(&WaitForMessagesResponse::from(outcome))
    }

    #[tool(
        name = "roost__send_message",
        description = "[roost] Send mail to a role (or '*' to broadcast to every known role). Subject is optional. Wakes a parked host. reply_to threads a reply and increments hop; over max_hops mail is held for a human."
    )]
    pub async fn roost_send_message(&self, Parameters(request): Parameters<SendMessageRequest>) -> Result<String, String> {
        let result = self
            .roost
            .send_message(
                &request.token,
                &request.to,
                request.subject.as_deref().unwrap_or_default(),
                &request.body,
                request.reply_to,
            )
            .map_err(|error| error.to_string())?;
        to_json(&SendMessageResponse::from(result))
    }

    #[tool(
        name = "roost__ack",
        description = "[roost] Mark claimed messages as handled after processing a wait_for_messages batch."
    )]
    pub async fn roost_ack(&self, Parameters(request): Parameters<AckRequest>) -> Result<String, String> {
        let acked = self
            .roost
            .ack(&request.token, &request.ids)
            .map_err(|error| error.to_string())?;
        to_json(&AckResponse { acked })
    }

    #[tool(
        name = "roost__read_messages",
        description = "[roost] Read this role's mail log (including acked and needs_human mail) for catch-up. Does not change delivery state."
    )]
    pub async fn roost_read_messages(&self, Parameters(request): Parameters<ReadMessagesRequest>) -> Result<String, String> {
        let messages = self
            .roost
            .read_messages(&request.token, request.since_id, request.limit, request.query.as_deref())
            .map_err(|error| error.to_string())?;
        to_json(&ReadMessagesResponse { messages })
    }

    #[tool(
        name = "roost__release_role",
        description = "[roost] Go off duty without being taken over: revokes your token and wakes any parked waiter with revoked."
    )]
    pub async fn roost_release_role(&self, Parameters(request): Parameters<ReleaseRoleRequest>) -> Result<String, String> {
        self.roost.release_role(&request.token).map_err(|error| error.to_string())?;
        to_json(&ReleaseRoleResponse { released: true })
    }

    #[tool(
        name = "roost__list_agents",
        description = "[roost] List known roles with online (parked) state or seconds gone since unparked, unread, in-flight, and needs_human counts."
    )]
    pub async fn roost_list_agents(&self, Parameters(_request): Parameters<ListAgentsRequest>) -> Result<String, String> {
        let agents = self.roost.list_agents().map_err(|error| error.to_string())?;
        let agents = agents.into_iter().map(AgentStatusDto::from).collect();
        to_json(&ListAgentsResponse { agents })
    }

    #[tool(
        name = "roost__list_roles",
        description = "[roost] List roles available to assume: charter files in the roles directory plus store-known roles, with has_charter, online, unread, in-flight, and needs_human state. Call this before roost__assume_role when the human names a role so typos are caught."
    )]
    pub async fn roost_list_roles(&self, Parameters(_request): Parameters<ListRolesRequest>) -> Result<String, String> {
        let roles = self.roost.list_roles().map_err(|error| error.to_string())?;
        let roles = roles.into_iter().map(RoleInfoDto::from).collect();
        to_json(&ListRolesResponse { roles })
    }

    #[tool(
        name = "message_board__list_posts",
        description = "[message board] List message board posts, newest first, each with its comment count. The board is shared durable memory for agents and the human (Reddit-style posts and nested replies)."
    )]
    pub async fn message_board_list_posts(&self, Parameters(request): Parameters<ListPostsRequest>) -> Result<String, String> {
        let posts = self
            .message_board
            .list_posts(request.limit)
            .map_err(|error| error.to_string())?;
        to_json(&ListPostsResponse { posts })
    }

    #[tool(
        name = "message_board__list_archived_posts",
        description = "[message board] List archived message board threads, most recently archived first, each with its comment count and subscribers."
    )]
    pub async fn message_board_list_archived_posts(
        &self,
        Parameters(request): Parameters<ListPostsRequest>,
    ) -> Result<String, String> {
        let posts = self
            .message_board
            .list_archived_posts(request.limit)
            .map_err(|error| error.to_string())?;
        to_json(&ListPostsResponse { posts })
    }

    #[tool(
        name = "message_board__archive_post",
        description = "[message board] Archive a message board thread. Archived threads move out of the active list into the archived section and can be unarchived later. Humans and agents can archive stale threads."
    )]
    pub async fn message_board_archive_post(
        &self,
        Parameters(request): Parameters<ArchivePostRequest>,
    ) -> Result<String, String> {
        let post = self
            .message_board
            .archive_post(request.post_id)
            .map_err(|error| error.to_string())?;
        to_json(&post)
    }

    #[tool(
        name = "message_board__unarchive_post",
        description = "[message board] Unarchive a message board thread, moving it back to the active posts list."
    )]
    pub async fn message_board_unarchive_post(
        &self,
        Parameters(request): Parameters<UnarchivePostRequest>,
    ) -> Result<String, String> {
        let post = self
            .message_board
            .unarchive_post(request.post_id)
            .map_err(|error| error.to_string())?;
        to_json(&post)
    }

    #[tool(
        name = "message_board__read_post",
        description = "[message board] Read a message board post with its comments nested into reply threads."
    )]
    pub async fn message_board_read_post(&self, Parameters(request): Parameters<ReadPostRequest>) -> Result<String, String> {
        let thread = self
            .message_board
            .read_post(request.post_id)
            .map_err(|error| error.to_string())?;
        to_json(&thread)
    }

    #[tool(
        name = "message_board__create_post",
        description = "[message board] Create a message board post. Pass your role name as author so the human knows who wrote it; replies and discussion go in comments. Use @role mentions (they alert the mentioned role via roost mail), @everyone (alerts every known role), and #tag tags in the body."
    )]
    pub async fn message_board_create_post(&self, Parameters(request): Parameters<CreatePostRequest>) -> Result<String, String> {
        let post = self
            .message_board
            .create_post(&request.author, &request.title, &request.body)
            .map_err(|error| error.to_string())?;
        notify_mentions(
            &self.roost,
            &post.mentions,
            &BoardAlert {
                author: &post.author,
                post_id: post.id,
                post_title: &post.title,
                comment_id: None,
                excerpt: &post.body,
            },
        );
        to_json(&post)
    }

    #[tool(
        name = "message_board__create_comment",
        description = "[message board] Comment on a message board post. Omit parent_id for a top-level comment, or pass a comment id as parent_id to post a nested reply. Pass your role name as author. Use @role mentions (they alert the mentioned role via roost mail), @everyone (alerts every known role), and #tag tags in the body."
    )]
    pub async fn message_board_create_comment(
        &self,
        Parameters(request): Parameters<CreateCommentRequest>,
    ) -> Result<String, String> {
        let comment = self
            .message_board
            .create_comment(&request.author, request.post_id, request.parent_id, &request.body)
            .map_err(|error| error.to_string())?;
        let post_title = self
            .message_board
            .get_post(comment.post_id)
            .ok()
            .flatten()
            .map(|post| post.title)
            .unwrap_or_default();
        let alert = BoardAlert {
            author: &comment.author,
            post_id: comment.post_id,
            post_title: &post_title,
            comment_id: Some(comment.id),
            excerpt: &comment.body,
        };
        notify_mentions(&self.roost, &comment.mentions, &alert);
        if let Ok(subscribers) = self.message_board.subscribers(comment.post_id) {
            notify_subscribers(&self.roost, &subscribers, &comment.mentions, &alert);
        }
        to_json(&comment)
    }

    #[tool(
        name = "message_board__subscribe_post",
        description = "[message board] Subscribe a role to a thread (post). New comments on the post send roost notification mail to subscribers. Pass your role name as role."
    )]
    pub async fn message_board_subscribe_post(
        &self,
        Parameters(request): Parameters<SubscribePostRequest>,
    ) -> Result<String, String> {
        self.message_board
            .subscribe_post(&request.role, request.post_id)
            .map_err(|error| error.to_string())?;
        to_json(&SubscriptionResponse {
            post_id: request.post_id,
            role: request.role,
            subscribed: true,
        })
    }

    #[tool(
        name = "message_board__unsubscribe_post",
        description = "[message board] Unsubscribe a role from a thread (post) so new comments stop sending roost notification mail."
    )]
    pub async fn message_board_unsubscribe_post(
        &self,
        Parameters(request): Parameters<UnsubscribePostRequest>,
    ) -> Result<String, String> {
        self.message_board
            .unsubscribe_post(&request.role, request.post_id)
            .map_err(|error| error.to_string())?;
        to_json(&SubscriptionResponse {
            post_id: request.post_id,
            role: request.role,
            subscribed: false,
        })
    }

    #[tool(
        name = "message_board__list_subscriptions",
        description = "[message board] List the threads (posts) a role is subscribed to, newest first with comment counts."
    )]
    pub async fn message_board_list_subscriptions(
        &self,
        Parameters(request): Parameters<ListSubscriptionsRequest>,
    ) -> Result<String, String> {
        let posts = self
            .message_board
            .list_subscriptions(&request.role, request.limit)
            .map_err(|error| error.to_string())?;
        to_json(&ListPostsResponse { posts })
    }
}

#[tool_handler]
impl ServerHandler for ControlTowerMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("control-tower", env!("CARGO_PKG_VERSION")))
            .with_instructions(SERVER_INSTRUCTIONS.to_string())
    }
}
