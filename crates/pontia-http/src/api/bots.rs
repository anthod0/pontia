use std::convert::Infallible;

use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::{HeaderMap, StatusCode},
    response::sse::{Event, KeepAlive, Sse},
};
use pontia_agent_control::{agent_clients::AgentClientService, client_contract::DetectionContext};
use pontia_bot::{
    conversation::{ConversationUpdate, Locale, ReplyRequest},
    messages::{
        TodoAction, TodoScope,
        topics::{CreateTopicInput, TopicListFilter, UpdateTopicInput},
    },
    records::{BotConfiguration, CreateError},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;
use tokio_stream::Stream;

use super::response::{ApiError, ApiResponse, ok};
use crate::BotState;

#[derive(Default, Deserialize)]
pub struct ListBots {
    #[serde(default)]
    include_archived: bool,
}

pub async fn list(
    State(state): State<BotState>,
    query: Result<Query<ListBots>, QueryRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Query(query) = query.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    Ok(ok(
        json!({"bots": state.bots().records().list_with_archived(query.include_archived).await?}),
    ))
}

pub async fn clients(State(state): State<BotState>) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let app = state.app();
    let service = AgentClientService::new(app.db(), app.control().clients());
    let vars = std::env::vars().collect();
    let clients: Vec<_> = service.list(&DetectionContext { vars: &vars, pontia_home: app.pontia_home() })
        .await?.into_iter()
        .filter(|client| client.enabled && state.bots().supports_bot_client(&client.client_type, &client.client_key))
        .map(|client| json!({"id": client.id, "client_type": client.client_type, "client_key": client.client_key, "name": client.name, "version": client.version}))
        .collect();
    Ok(ok(json!({"clients": clients})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateBot {
    #[serde(flatten)]
    configuration: BotConfiguration,
    #[serde(default)]
    locale: Locale,
}

pub async fn create(
    State(state): State<BotState>,
    request: Result<Json<CreateBot>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    create_bot(&state, request).await
}

pub async fn session_create(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<BotToolRequest<CreateBot>>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    state
        .bots()
        .require_bot(&request.session_id)
        .await
        .map_err(bot_tool_error)?;
    create_bot(&state, request.input).await
}

async fn create_bot(
    state: &BotState,
    request: CreateBot,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    validate_client(state, &request.configuration)?;
    let bot = state
        .bots()
        .create_bot(request.configuration, request.locale)
        .await
        .map_err(|error| match error {
            CreateError::Rejected(error) => error.into(),
            error => ApiError::custom(
                StatusCode::INTERNAL_SERVER_ERROR,
                "bot_initialization_failed",
                error.to_string(),
            ),
        })?;
    Ok(ok(json!({"bot": bot})))
}

pub async fn update(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
    request: Result<Json<BotConfiguration>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    validate_client(&state, &request)?;
    Ok(ok(
        json!({"bot": state.bots().records().update(&bot_id, request).await?}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instructions {
    content: String,
}

pub async fn instructions(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let content = state.bots().records().instructions(&bot_id).await?;
    Ok(ok(json!({"content": content})))
}

pub async fn write_instructions(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
    request: Result<Json<Instructions>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    state
        .bots()
        .records()
        .write_instructions(&bot_id, request.content)
        .await?;
    Ok(ok(json!({})))
}

pub async fn archive(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.bots().clone();
    let bot = tokio::spawn(async move { service.archive(&bot_id).await })
        .await
        .map_err(|error| pontia_core::Error::Domain(error.to_string()))??;
    Ok(ok(json!({"bot": bot})))
}

pub async fn unarchive(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    Ok(ok(json!({"bot": state.bots().unarchive(&bot_id).await?})))
}

pub async fn deletion_blockers(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    Ok(ok(json!(state.bots().deletion_blockers(&bot_id).await?)))
}

pub async fn delete(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.bots().clone();
    let id = bot_id.clone();
    // Finish deletion even if the client disconnects mid-request.
    tokio::spawn(async move { service.delete(&id).await })
        .await
        .map_err(|error| pontia_core::Error::Domain(error.to_string()))??;
    Ok(ok(json!({"bot_id": bot_id})))
}

fn validate_client(state: &BotState, request: &BotConfiguration) -> Result<(), ApiError> {
    if !state
        .bots()
        .supports_bot_client(&request.client_type, &request.client_key)
    {
        return Err(ApiError::invalid_request(
            "This client cannot run a Bot Session",
        ));
    }
    Ok(())
}

pub async fn reload_topic(
    State(state): State<BotState>,
    Path((bot_id, topic_id)): Path<(String, String)>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    state.bots().reload_topic(&bot_id, &topic_id).await?;
    Ok(ok(json!({"topic_id": topic_id})))
}

pub async fn reload(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    state.bots().reload(&bot_id).await?;
    Ok(ok(json!({"bot_id": bot_id})))
}

pub async fn chat(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    Ok(ok(json!(state.bots().chat(&bot_id).await?)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineQuery {
    before: Option<String>,
    around: Option<String>,
    limit: Option<u32>,
}

pub async fn timeline(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
    query: Result<Query<TimelineQuery>, QueryRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Query(query) = query.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    let page = state
        .bots()
        .timeline(
            &bot_id,
            query.before.as_deref(),
            query.around.as_deref(),
            query.limit.unwrap_or(50),
        )
        .await?;
    Ok(ok(json!(page)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default, rename = "type")]
    kind: pontia_bot::messages::SearchType,
    before: Option<String>,
    limit: Option<u32>,
}

pub async fn search(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
    query: Result<Query<SearchQuery>, QueryRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Query(query) = query.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    let page = state
        .bots()
        .search_messages(
            &bot_id,
            &query.q,
            query.kind,
            query.before.as_deref(),
            query.limit.unwrap_or(20),
        )
        .await?;
    Ok(ok(json!(page)))
}

mod cowork;
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum SendInput {
    Text {
        content: String,
        topic_id: Option<String>,
    },
    Cowork {
        cowork: cowork::Cowork,
        #[serde(default)]
        files: Vec<cowork::Upload>,
    },
}
pub async fn send(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
    request: Result<Json<SendInput>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    let (content, topic_id) = match request {
        SendInput::Text { content, topic_id } => (content, topic_id),
        SendInput::Cowork { cowork, files } => (cowork.render(&files)?, None),
    };
    Ok(ok(
        json!({"message": state.bots().send_in_topic(&bot_id, &content, topic_id.as_deref()).await?}),
    ))
}

pub async fn create_topic(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
    request: Result<Json<CreateTopicInput>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(input) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    create_topic_for_bot(&state, &bot_id, input).await
}

async fn create_topic_for_bot(
    state: &BotState,
    bot_id: &str,
    input: CreateTopicInput,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let created = state
        .bots()
        .create_topic(bot_id, input)
        .await
        .map_err(|error| match error {
            pontia_core::Error::Conflict {
                code: "topic_already_exists",
                message: topic_id,
            } => ApiError::custom_with_meta(
                StatusCode::CONFLICT,
                "topic_already_exists",
                "A topic already exists for this message",
                json!({"topic_id": topic_id}),
            ),
            other => other.into(),
        })?;
    Ok(ok(json!(created)))
}

pub async fn update_topic(
    State(state): State<BotState>,
    Path((bot_id, topic_id)): Path<(String, String)>,
    request: Result<Json<UpdateTopicInput>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(input) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    update_topic_for_bot(&state, &bot_id, &topic_id, input, None).await
}

async fn update_topic_for_bot(
    state: &BotState,
    bot_id: &str,
    topic_id: &str,
    input: UpdateTopicInput,
    topic_session: Option<&str>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    if input.title.is_none() && input.status.is_none() && input.pinned.is_none() {
        return Err(ApiError::invalid_request(
            "Provide a title, status, or pinned value",
        ));
    }
    let topic = state
        .bots()
        .update_topic_for_session(bot_id, topic_id, input, topic_session)
        .await
        .map_err(bot_tool_error)?;
    Ok(ok(json!({"topic": topic})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopicListQuery {
    #[serde(default)]
    filter: TopicListFilter,
    before: Option<String>,
    limit: Option<u32>,
}

pub async fn list_topics(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
    query: Result<Query<TopicListQuery>, QueryRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Query(query) = query.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    let page = state
        .bots()
        .list_topics(
            &bot_id,
            query.filter,
            query.before.as_deref(),
            query.limit.unwrap_or(30),
        )
        .await?;
    Ok(ok(json!(page)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopicMessagesQuery {
    before: Option<String>,
    around: Option<String>,
    limit: Option<u32>,
}

pub async fn topic_messages(
    State(state): State<BotState>,
    Path((bot_id, topic_id)): Path<(String, String)>,
    query: Result<Query<TopicMessagesQuery>, QueryRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Query(query) = query.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    let page = state
        .bots()
        .topic_messages_page(
            &bot_id,
            &topic_id,
            query.before.as_deref(),
            query.around.as_deref(),
            query.limit.unwrap_or(50),
        )
        .await?;
    Ok(ok(json!(page)))
}

#[derive(Deserialize)]
pub struct TodoQuery {
    #[serde(default)]
    main_only: bool,
    topic_id: Option<String>,
}

pub async fn bookmarks(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    Ok(ok(json!(state.bots().bookmarks(&bot_id).await?)))
}

pub async fn unbookmark(
    State(state): State<BotState>,
    Path((bot_id, message_id)): Path<(String, String)>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    Ok(ok(
        json!({"message": state.bots().change_bookmark(&bot_id, &message_id, false).await?}),
    ))
}

pub async fn bookmark(
    State(state): State<BotState>,
    Path((bot_id, message_id)): Path<(String, String)>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    Ok(ok(
        json!({"message": state.bots().change_bookmark(&bot_id, &message_id, true).await?}),
    ))
}

pub async fn todos(
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
    query: Result<Query<TodoQuery>, QueryRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Query(query) = query.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    let scope = match (query.main_only, query.topic_id.as_deref()) {
        (true, None) => TodoScope::Main,
        (false, Some(id)) => TodoScope::Topic(id),
        (false, None) => TodoScope::All,
        (true, Some(_)) => {
            return Err(ApiError::invalid_request(
                "Choose either main_only or topic_id",
            ));
        }
    };
    Ok(ok(json!(state.bots().scoped_todos(&bot_id, scope).await?)))
}

pub async fn resolve_todo(
    State(state): State<BotState>,
    Path((bot_id, message_id)): Path<(String, String)>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    Ok(ok(
        json!({"message": state.bots().change_todo(&bot_id, &message_id, TodoAction::Resolve).await?}),
    ))
}

pub async fn mark_todo(
    State(state): State<BotState>,
    Path((bot_id, message_id)): Path<(String, String)>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    Ok(ok(
        json!({"message": state.bots().change_todo(&bot_id, &message_id, TodoAction::Mark).await?}),
    ))
}

#[derive(Deserialize)]
pub struct SessionTodo {
    session_id: String,
    command: TodoCommand,
}
#[derive(Deserialize)]
struct TodoCommand {
    action: TodoAction,
    input: TodoTarget,
}
#[derive(Deserialize)]
struct TodoTarget {
    message_id: String,
}

pub async fn session_todo(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<SessionTodo>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    let (message, changed) = state
        .bots()
        .session_todo(
            &request.session_id,
            &request.command.input.message_id,
            request.command.action,
        )
        .await
        .map_err(bot_tool_error)?;
    Ok(ok(
        json!({"message_id":message.id,"todo":message.todo,"changed":changed}),
    ))
}

pub async fn message_context(
    State(state): State<BotState>,
    Path((bot_id, message_id)): Path<(String, String)>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    Ok(ok(json!(
        state.bots().message_context(&bot_id, &message_id).await?
    )))
}

pub async fn retry(
    State(state): State<BotState>,
    Path((bot_id, message_id)): Path<(String, String)>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    Ok(ok(
        json!({"message": state.bots().retry(&bot_id, &message_id).await?}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotToolRequest<T> {
    session_id: String,
    input: T,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetDescription {
    description: String,
}

pub async fn set_description(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<BotToolRequest<SetDescription>>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    let bot = state
        .bots()
        .set_own_description(&request.session_id, &request.input.description)
        .await
        .map_err(bot_tool_error)?;
    Ok(ok(json!({"description": bot.description})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerList {}

pub async fn peer_list(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<BotToolRequest<PeerList>>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    Ok(ok(
        json!({"bots":state.bots().peer_list(&request.session_id).await.map_err(bot_tool_error)?}),
    ))
}

pub async fn peer_send(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<BotToolRequest<pontia_bot::conversation::peer::PeerSend>>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    Ok(ok(json!(
        state
            .bots()
            .peer_send(&request.session_id, request.input)
            .await
            .map_err(bot_tool_error)?
    )))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetTopicSummary {
    summary: String,
}

pub async fn topic_set_summary(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<BotToolRequest<SetTopicSummary>>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    state
        .bots()
        .set_topic_summary(&request.session_id, &request.input.summary)
        .await
        .map_err(bot_tool_error)?;
    Ok(ok(json!({"updated": true})))
}

async fn main_bot_id(
    state: &BotState,
    headers: &HeaderMap,
    session: &str,
) -> Result<String, ApiError> {
    super::bot_context::authorize_tool(state, headers, session).await?;
    Ok(state
        .bots()
        .require_bot(session)
        .await
        .map_err(bot_tool_error)?
        .bot_id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotCreateTopic {
    title: String,
    root_message_id: Option<String>,
    #[serde(default)]
    include_context: bool,
}

pub async fn topic_create(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<BotToolRequest<BotCreateTopic>>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    let bot_id = main_bot_id(&state, &headers, &request.session_id).await?;
    let input = request.input;
    create_topic_for_bot(
        &state,
        &bot_id,
        CreateTopicInput {
            title: input.title,
            root_message_id: input.root_message_id,
            include_context: input.include_context,
            first_message: None,
        },
    )
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotUpdateTopic {
    topic_id: String,
    #[serde(flatten)]
    changes: UpdateTopicInput,
}

pub async fn topic_update(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<BotToolRequest<BotUpdateTopic>>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    let (bot_id, own_topic) = state
        .bots()
        .require_conversation_session(&request.session_id)
        .await
        .map_err(bot_tool_error)?;
    if own_topic
        .as_ref()
        .is_some_and(|id| id != &request.input.topic_id)
    {
        return Err(super::authentication::forbidden());
    }
    update_topic_for_bot(
        &state,
        &bot_id,
        &request.input.topic_id,
        request.input.changes,
        own_topic.map(|_| request.session_id.as_str()),
    )
    .await
}

#[derive(Deserialize)]
pub struct DiscoverTopics {
    #[serde(default)]
    all: bool,
    bot_id: Option<String>,
    #[serde(flatten)]
    page: TopicListQuery,
}

pub async fn topic_list(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<BotToolRequest<DiscoverTopics>>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    let query = request.input.page;
    let page = state
        .bots()
        .bot_topic_page(
            &request.session_id,
            request.input.all,
            request.input.bot_id.as_deref(),
            query.filter,
            query.before.as_deref(),
            query.limit.unwrap_or(30),
        )
        .await
        .map_err(bot_tool_error)?;
    Ok(ok(json!(page)))
}

pub async fn topic_send(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<BotToolRequest<pontia_bot::conversation::peer::TopicSend>>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    Ok(ok(json!(
        state
            .bots()
            .topic_send(&request.session_id, request.input)
            .await
            .map_err(bot_tool_error)?
    )))
}

pub async fn chat_history(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<
        Json<BotToolRequest<pontia_bot::conversation::chat_history::ChatQuery>>,
        JsonRejection,
    >,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    let result = state
        .bots()
        .chat_history(&request.session_id, request.input)
        .await
        .map_err(bot_tool_error)?;
    Ok(ok(json!(result)))
}

pub async fn link_message(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<BotToolRequest<pontia_bot::messages::MessageLinks>>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    state
        .bots()
        .link_message(&request.session_id, &request.input)
        .await
        .map_err(bot_tool_error)?;
    Ok(ok(json!(request.input)))
}

pub(super) fn bot_tool_error(error: pontia_core::Error) -> ApiError {
    match error {
        pontia_core::Error::Conflict {
            code: "bot_session_required",
            message,
        } => ApiError::custom(StatusCode::FORBIDDEN, "forbidden", message),
        error => error.into(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplySession {
    session_id: String,
}

pub async fn acknowledge_reply(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<ReplySession>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    state
        .bots()
        .acknowledge_reply(&request.session_id)
        .await
        .map_err(bot_tool_error)?;
    Ok(ok(json!({})))
}

pub async fn reply(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<ReplyRequest>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    let sent = state
        .bots()
        .send_to_user(request)
        .await
        .map_err(bot_tool_error)?;
    Ok(ok(
        json!({"sent": true, "message_id": sent.message.id, "todo": sent.message.todo.is_some(), "resolved": sent.resolved, "already_resolved": sent.already_resolved}),
    ))
}

#[derive(Default, Deserialize)]
pub struct StreamOptions {
    #[serde(default)]
    timeline: bool,
}

pub async fn stream(
    triggers: Option<axum::Extension<pontia_trigger::TriggerService>>,
    Query(options): Query<StreamOptions>,
    State(state): State<BotState>,
    Path(bot_id): Path<String>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    state.bots().records().get(&bot_id).await?;
    let mut updates = state.bots().subscribe(&bot_id);
    let mut events = state.app().control().agent_events().subscribe();
    let workflows = state.bots().workflows().cloned();
    let mut trigger_changes = triggers.as_ref().map(|service| service.subscribe_changes());
    let mut workflow_changes = workflows
        .as_ref()
        .map(|service| service.subscribe_changes());
    let stream = async_stream::stream! {
        yield Ok(update_event(ConversationUpdate::Reset, options.timeline));
        loop {
            let update = tokio::select! {
                update = updates.recv() => match update {
                    Ok(update) => update,
                    Err(RecvError::Lagged(_)) => {
                        updates = updates.resubscribe();
                        events = events.resubscribe();
                        if let Some(changes) = &mut workflow_changes {
                            *changes = changes.resubscribe();
                        }
                        ConversationUpdate::Reset
                    }
                    Err(RecvError::Closed) => break,
                },
                event = events.recv() => match event {
                    Ok(event) => match state.bots().event_update(&bot_id, &event).await {
                        Ok(Some(update)) => update,
                        Ok(None) => continue,
                        Err(error) => {
                            tracing::warn!(%bot_id, %error, "Bot event stream lookup failed");
                            break;
                        }
                    },
                    Err(RecvError::Lagged(_)) => {
                        updates = updates.resubscribe();
                        events = events.resubscribe();
                        if let Some(changes) = &mut workflow_changes {
                            *changes = changes.resubscribe();
                        }
                        ConversationUpdate::Reset
                    }
                    Err(RecvError::Closed) => break,
                },
                change = receive_change(&mut trigger_changes) => match change {
                    Ok(target) if target.as_bot() == Some(bot_id.as_str()) => ConversationUpdate::Changed,
                    Ok(target) => {
                        let Some((bot, topic)) = target.as_bot_topic() else { continue };
                        if bot != bot_id { continue; }
                        ConversationUpdate::TopicChanged { topic_id: topic.into() }
                    }
                    Err(RecvError::Lagged(_)) => ConversationUpdate::Reset,
                    Err(RecvError::Closed) => break,
                },
                change = receive_change(&mut workflow_changes) => match change {
                    Ok(change) => {
                        let Some(workflows) = &workflows else { continue };
                        match workflows.delivery_target(&change.workflow_id).await {
                            Ok(Some(pontia_core::delivery::DeliveryTarget::Application {
                                application_id,
                                target_id,
                            })) if application_id == "bot" && target_id == bot_id => {
                                ConversationUpdate::Changed
                            }
                            Ok(Some(target)) => {
                                let Some((bot, topic)) = target.as_bot_topic() else { continue };
                                if bot != bot_id { continue; }
                                ConversationUpdate::TopicActivityChanged { topic_id: topic.into() }
                            }
                            Ok(_) => continue,
                            Err(error) => {
                                tracing::warn!(%bot_id, workflow_id = %change.workflow_id, %error, "Bot Workflow event stream lookup failed");
                                break;
                            }
                        }
                    }
                    Err(RecvError::Lagged(_)) => {
                        updates = updates.resubscribe();
                        events = events.resubscribe();
                        if let Some(changes) = &mut workflow_changes {
                            *changes = changes.resubscribe();
                        }
                        ConversationUpdate::Reset
                    }
                    Err(RecvError::Closed) => break,
                },
            };
            let update = if options.timeline && let ConversationUpdate::TopicActivityChanged { topic_id } = update {
                match state.bots().topic_work_status(&bot_id, &topic_id).await {
                    Ok(work_status) => ConversationUpdate::TopicActivity { topic_id, work_status },
                    Err(pontia_core::Error::NotFound(_)) => continue,
                    Err(error) => {
                        tracing::warn!(%bot_id, %topic_id, %error, "Bot stream Topic status lookup failed");
                        break;
                    }
                }
            } else { update };
            yield Ok(update_event(update, options.timeline));
        }
    };
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

async fn receive_change<T: Clone>(
    changes: &mut Option<tokio::sync::broadcast::Receiver<T>>,
) -> Result<T, RecvError> {
    match changes {
        Some(changes) => changes.recv().await,
        None => std::future::pending().await,
    }
}

fn update_event(update: ConversationUpdate, timeline: bool) -> Event {
    let data = if timeline {
        Event::default().json_data(update)
    } else {
        Event::default().json_data(match update {
            ConversationUpdate::Typing => "typing",
            _ => "changed",
        })
    };
    data.expect("serializable conversation update")
}

/// Run one maintenance round without changing the hourly timer.
pub async fn dream(State(state): State<BotState>) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.dreaming().clone();
    let session_id = tokio::spawn(async move { service.start().await })
        .await
        .map_err(|error| pontia_core::Error::Domain(error.to_string()))??;
    Ok(ok(json!({"session_id": session_id})))
}
