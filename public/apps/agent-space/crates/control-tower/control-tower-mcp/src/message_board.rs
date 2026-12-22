use message_board_core::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreatePostRequest {
    pub author: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreateCommentRequest {
    pub author: String,
    pub post_id: i64,
    pub parent_id: Option<i64>,
    pub body: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadPostRequest {
    pub post_id: i64,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ListPostsRequest {
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct ListPostsResponse {
    pub posts: Vec<PostListing>,
}
