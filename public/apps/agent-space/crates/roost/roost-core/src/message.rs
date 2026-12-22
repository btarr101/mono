use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Message {
    pub id: i64,
    pub from: String,
    pub to: String,
    pub subject: String,
    pub body: String,
    pub reply_to: Option<i64>,
    pub hop: u32,
    pub created_at: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryState {
    Unread,
    Claimed,
    Acked,
    NeedsHuman,
}

impl DeliveryState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unread => "unread",
            Self::Claimed => "claimed",
            Self::Acked => "acked",
            Self::NeedsHuman => "needs_human",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "unread" => Some(Self::Unread),
            "claimed" => Some(Self::Claimed),
            "acked" => Some(Self::Acked),
            "needs_human" => Some(Self::NeedsHuman),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct MailboxEntry {
    #[serde(flatten)]
    pub message: Message,
    pub recipient: String,
    pub state: DeliveryState,
}
