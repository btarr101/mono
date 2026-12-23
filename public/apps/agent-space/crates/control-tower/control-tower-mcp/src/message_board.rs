use message_board_core::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct CreatePostRequest {
    pub author: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct CreateCommentRequest {
    pub author: String,
    pub post_id: i64,
    pub parent_id: Option<i64>,
    pub body: String,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct ReadPostRequest {
    pub post_id: i64,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct ArchivePostRequest {
    pub post_id: i64,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct UnarchivePostRequest {
    pub post_id: i64,
}

#[derive(Debug, Default, Deserialize, JsonSchema, Serialize)]
pub struct ListPostsRequest {
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct SubscribePostRequest {
    pub role: String,
    pub post_id: i64,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct UnsubscribePostRequest {
    pub role: String,
    pub post_id: i64,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct ListSubscriptionsRequest {
    pub role: String,
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct ListPostsResponse {
    pub posts: Vec<PostListing>,
}

#[derive(Debug, Serialize)]
pub struct SubscriptionResponse {
    pub post_id: i64,
    pub role: String,
    pub subscribed: bool,
}
