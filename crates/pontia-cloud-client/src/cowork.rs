use super::{CloudClient, RequestError};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Deserialize, PartialEq)]
pub struct DeviceHeartbeat {
    pub heartbeat_secs: std::num::NonZeroU32,
    #[serde(default)]
    pub bound_local_bot_ids: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BotStatus {
    Idle,
    Processing,
    Offline,
    Archived,
}

#[derive(Serialize, PartialEq)]
pub struct BotMetadata<Shape, Color> {
    pub display_name: String,
    pub description: Option<String>,
    pub avatar_shape: Shape,
    pub avatar_color: Color,
}

#[derive(Serialize)]
pub struct Reply<'a> {
    pub request_id: Uuid,
    pub body: &'a str,
    #[serde(skip_serializing_if = "<[Uuid]>::is_empty")]
    pub attachment_ids: &'a [Uuid],
}

#[derive(Deserialize)]
pub struct ContextPage {
    pub messages: Vec<ContextMessage>,
    pub has_more: bool,
    pub next_before: Option<Uuid>,
}

#[derive(Deserialize)]
pub struct ContextMessage {
    pub id: Uuid,
    pub sender: String,
    pub created_at: String,
    pub body: String,
}

#[derive(Deserialize)]
pub struct PublishedReply {
    pub id: Uuid,
    pub seq: u64,
    #[serde(default)]
    pub sender_left: bool,
    #[serde(default)]
    pub attachments: Vec<PublishedAttachment>,
}

#[derive(Deserialize)]
pub struct PublishedAttachment {
    pub id: Uuid,
}

#[derive(Serialize)]
pub struct UploadFile {
    pub filename: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub content_type: &'static str,
}

#[derive(Serialize)]
struct UploadRequest<'a> {
    request_id: Uuid,
    files: &'a [&'a UploadFile],
}

#[derive(Deserialize)]
struct UploadGrants {
    uploads: Vec<UploadGrant>,
}

#[derive(Deserialize)]
pub struct UploadGrant {
    pub file_id: Uuid,
    pub deduplicated: bool,
    pub upload_url: Option<String>,
}

impl CloudClient {
    pub async fn request_context(
        &self,
        request_id: Uuid,
        limit: u8,
        before: Option<Uuid>,
    ) -> Result<ContextPage, RequestError> {
        #[derive(Serialize)]
        struct Query {
            request_id: Uuid,
            limit: u8,
            #[serde(skip_serializing_if = "Option::is_none")]
            before: Option<Uuid>,
        }
        self.post_json(
            "api/remote/cowork/context",
            &Query {
                request_id,
                limit,
                before,
            },
        )
        .await?
        .json()
        .await
        .map_err(RequestError::Transport)
    }

    pub async fn reply(&self, reply: &Reply<'_>) -> Result<PublishedReply, RequestError> {
        self.post_json("api/remote/cowork/reply", reply)
            .await?
            .json()
            .await
            .map_err(RequestError::Transport)
    }
    pub async fn reply_upload_grants(
        &self,
        request_id: Uuid,
        files: &[&UploadFile],
    ) -> Result<Vec<UploadGrant>, RequestError> {
        let grants: UploadGrants = self
            .post_json(
                "api/remote/cowork/reply/upload-grants",
                &UploadRequest { request_id, files },
            )
            .await?
            .json()
            .await
            .map_err(RequestError::Transport)?;
        Ok(grants.uploads)
    }
    pub async fn heartbeat(&self, device: Uuid) -> Result<DeviceHeartbeat, RequestError> {
        self.post_json(
            &format!("/api/remote/cowork/devices/{device}/heartbeat"),
            &(),
        )
        .await?
        .json()
        .await
        .map_err(RequestError::Transport)
    }

    fn device_bot_url(&self, device: Uuid, bot: &str) -> Url {
        let mut url = self.origin.clone();
        url.path_segments_mut()
            .expect("HTTP origin")
            .clear()
            .extend([
                "api",
                "remote",
                "cowork",
                "devices",
                &device.to_string(),
                "bots",
                bot,
            ]);
        url
    }

    pub async fn update_bot_status(
        &self,
        device: Uuid,
        bot: &str,
        status: BotStatus,
    ) -> Result<(), RequestError> {
        let mut url = self.device_bot_url(device, bot);
        url.path_segments_mut().expect("HTTP origin").push("status");
        self.send(
            self.http
                .put(url)
                .json(&serde_json::json!({"work_status": status})),
        )
        .await
        .map(|_| ())
    }

    pub async fn update_bot_metadata(
        &self,
        device: Uuid,
        bot: &str,
        metadata: &BotMetadata<impl Serialize, impl Serialize>,
    ) -> Result<(), RequestError> {
        self.send(
            self.http
                .patch(self.device_bot_url(device, bot))
                .json(metadata),
        )
        .await
        .map(|_| ())
    }

    pub async fn delete_bot(&self, device: Uuid, bot: &str) -> Result<(), RequestError> {
        self.send(self.http.delete(self.device_bot_url(device, bot)))
            .await
            .map(|_| ())
    }
}
