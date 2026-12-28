use crate::identity::{BotAccess, BotRole};
use std::sync::Arc;

use sqlx::SqlitePool;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{storage::Store, *};

const SEARCH_SEED_LIMIT: usize = 3;
const SEARCH_NEIGHBOR_LIMIT: usize = 5;

#[derive(Clone)]
pub struct MemoryService {
    store: Store,
    clock: Arc<dyn Fn() -> OffsetDateTime + Send + Sync>,
}

impl MemoryService {
    pub fn new(pool: SqlitePool) -> Self {
        Self::with_index(SemanticIndexCoordinator::new(pool))
    }

    pub fn with_clock(
        pool: SqlitePool,
        clock: impl Fn() -> OffsetDateTime + Send + Sync + 'static,
    ) -> Self {
        Self {
            clock: Arc::new(clock),
            ..Self::new(pool)
        }
    }

    pub fn with_index(semantic: SemanticIndexCoordinator) -> Self {
        Self {
            store: Store {
                pool: semantic.pool().clone(),
                semantic,
            },
            clock: Arc::new(OffsetDateTime::now_utc),
        }
    }

    pub fn semantic(&self) -> &SemanticIndexCoordinator {
        &self.store.semantic
    }

    pub async fn execute(
        &self,
        access: &BotAccess,
        command: MemoryCommand,
    ) -> Result<MemoryResponse> {
        use MemoryCommand::*;
        let bot = matches!(access.role, BotRole::Bot | BotRole::Topic);
        let allowed = match &command {
            List {} | Delete { .. } => bot,
            Create(input) => {
                bot || (access.role == BotRole::Dreaming && input.kind != MemoryKind::User)
            }
            Update(input) => {
                if input.kind == MemoryKind::User {
                    bot
                } else {
                    access.role == BotRole::Dreaming
                }
            }
            Archive(_) => bot || access.role == BotRole::Dreaming,
            Use(_) => matches!(access.role, BotRole::Bot | BotRole::Topic),
            Link(_) | Unlink(_) | Pending { .. } | Organize { .. } => {
                access.role == BotRole::Dreaming
            }
            Read(_) | Search(_) | Neighbors(_) => access.role != BotRole::Helper,
        };
        if !allowed {
            return Err(Error::Forbidden);
        }
        let editor = if bot {
            MemoryAuthor::Bot
        } else {
            MemoryAuthor::Dreaming
        };
        let workspace = access.workspace_id.as_deref();
        let now = (self.clock)().to_offset(time::UtcOffset::UTC);
        match command {
            List {} => Ok(MemoryResponse::Read {
                memories: self.store.user_memories(workspace).await?,
            }),
            Pending {
                after,
                limit: requested,
            } => {
                validate_optional_id(after.as_deref())?;
                let limit = limit(requested, 30, 100)?;
                let mut memories = self
                    .store
                    .pending(workspace, after.as_deref(), limit)
                    .await?;
                let has_more = memories.len() > limit;
                memories.truncate(limit);
                let next_cursor = has_more.then(|| memories.last().unwrap().id.clone());
                Ok(MemoryResponse::Neighbors {
                    memories,
                    next_cursor,
                })
            }
            Organize { id, organized } => {
                validate_id(&id)?;
                self.store
                    .organize(&id, organized, workspace, &now.format(&Rfc3339)?)
                    .await?;
                Ok(MemoryResponse::Changed { affected: 1 })
            }
            Create(input) => {
                if access.workspace_id.is_some() && access.workspace_id != input.workspace_id {
                    return Err(Error::Forbidden);
                }
                self.create(input, editor, now).await
            }
            Update(input) => {
                self.edit(MemoryEdit::Update(input), workspace, editor, now)
                    .await
            }
            Delete { id } => {
                self.edit(
                    MemoryEdit::Archive(ArchiveMemory { id, archived: true }),
                    workspace,
                    editor,
                    now,
                )
                .await
            }
            Archive(input) => {
                self.edit(MemoryEdit::Archive(input), workspace, editor, now)
                    .await
            }
            Link(input) => {
                self.edit(MemoryEdit::Link(input), workspace, editor, now)
                    .await
            }
            Unlink(input) => {
                self.edit(MemoryEdit::Unlink(input), workspace, editor, now)
                    .await
            }
            Read(input) => {
                validate_ids(&input.ids)?;
                let workspace = scope(access, input.workspace_id.as_deref())?;
                Ok(MemoryResponse::Read {
                    memories: self.store.read(&input.ids, workspace, bot).await?,
                })
            }
            Use(input) => {
                validate_ids(&input.ids)?;
                let workspace = scope(access, input.workspace_id.as_deref())?;
                let affected = self
                    .store
                    .feedback(&input.ids, workspace, &now.format(&Rfc3339)?)
                    .await?;
                Ok(MemoryResponse::Changed { affected })
            }
            Search(input) => {
                let limit = limit(input.limit, 10, 30)?;
                let chat = match (input.scope, access.bot_id.as_deref()) {
                    (SearchScope::Memory, _) | (SearchScope::All, None) => None,
                    (SearchScope::Chat, None) => return Err(Error::Forbidden),
                    (_, Some(_)) => {
                        let page = crate::messages::MessageService::new(self.store.pool.clone())
                            .search(
                                input.bot_id.as_deref(),
                                &input.query,
                                input.kind,
                                input.before.as_deref(),
                                limit as u32,
                            )
                            .await
                            .map_err(Error::Chat)?;
                        Some(ChatSearchPage::from(page))
                    }
                };
                let memory = if input.scope == SearchScope::Chat {
                    None
                } else {
                    Some(self.search_memories(access, input, limit, now).await?)
                };
                Ok(MemoryResponse::Search { memory, chat })
            }
            Neighbors(input) => {
                validate_id(&input.id)?;
                validate_optional_id(input.after.as_deref())?;
                let limit = limit(input.limit, 30, 100)?;
                let workspace = scope(access, input.workspace_id.as_deref())?;
                let mut memories = self
                    .store
                    .neighbors(&input.id, workspace, bot, input.after.as_deref(), limit)
                    .await?;
                let has_more = memories.len() > limit;
                memories.truncate(limit);
                let next_cursor = if has_more {
                    memories.last().map(|m| m.id.clone())
                } else {
                    None
                };
                Ok(MemoryResponse::Neighbors {
                    memories,
                    next_cursor,
                })
            }
        }
    }

    async fn search_memories(
        &self,
        access: &BotAccess,
        input: SearchMemories,
        limit: usize,
        now: OffsetDateTime,
    ) -> Result<MemorySearchPage> {
        let workspace = scope(access, input.workspace_id.as_deref())?;
        let query = search_terms(&input.query);
        if query.is_empty() {
            return Err(Error::InvalidInput(
                "query must contain searchable text".into(),
            ));
        }
        let vector = if input.mode == SearchMode::Fts {
            None
        } else {
            self.semantic().query(input.query).await
        };
        let mut results = self
            .store
            .search(&query, workspace, vector.as_deref(), now, limit)
            .await?;
        let has_more = results.len() > limit;
        results.truncate(limit);
        if !results.is_empty() && results.len() < limit {
            let ids: Vec<_> = results.iter().map(|hit| hit.memory.id.as_str()).collect();
            let remaining = (limit - results.len()).min(SEARCH_NEIGHBOR_LIMIT);
            let neighbors = self
                .store
                .search_neighbors(&ids, SEARCH_SEED_LIMIT, workspace, remaining)
                .await?;
            // Graph-only hits have no text match to score.
            results.extend(neighbors.into_iter().map(|memory| MemoryHit {
                memory,
                relevance: 0.0,
                score: 0.0,
            }));
        }
        Ok(MemorySearchPage { results, has_more })
    }

    async fn create(
        &self,
        mut input: CreateMemory,
        author: MemoryAuthor,
        now: OffsetDateTime,
    ) -> Result<MemoryResponse> {
        validate_content(&input.content, input.sources.as_deref())?;
        validate_optional_id(input.workspace_id.as_deref())?;
        validate_optional_id(input.session_id.as_deref())?;
        input.occurred_at = occurred_at(input.occurred_at)?;
        let memory = self
            .store
            .create(input, author, &now.format(&Rfc3339)?)
            .await?;
        Ok(MemoryResponse::Created { memory })
    }

    /// Read-only listing for the Dashboard user. It does not record use.
    pub async fn list(&self, input: ListMemories) -> Result<MemoryPage> {
        let limit = limit(input.limit, 50, 100)?;
        let terms = input
            .q
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(search_terms);
        let cursor = input
            .cursor
            .as_deref()
            .map(decode_list_cursor)
            .transpose()?;
        let (mut memories, total) = self
            .store
            .list(terms.as_deref(), input.kind, cursor, limit)
            .await?;
        let has_more = memories.len() > limit;
        memories.truncate(limit);
        let next_cursor = has_more
            .then(|| {
                memories
                    .last()
                    .map(|m| format!("{}/{}", m.updated_at, m.id))
            })
            .flatten();
        Ok(MemoryPage {
            memories,
            total,
            next_cursor,
        })
    }

    pub async fn graph(&self) -> Result<MemoryGraph> {
        self.store.graph().await
    }

    pub async fn edit_from_dashboard(&self, edit: MemoryEdit) -> Result<MemoryResponse> {
        self.edit(
            edit,
            None,
            MemoryAuthor::User,
            (self.clock)().to_offset(time::UtcOffset::UTC),
        )
        .await
    }

    async fn edit(
        &self,
        edit: MemoryEdit,
        workspace: Option<&str>,
        editor: MemoryAuthor,
        now: OffsetDateTime,
    ) -> Result<MemoryResponse> {
        use MemoryEdit::*;
        match edit {
            Create(input) => {
                if input.kind != MemoryKind::User {
                    return Err(Error::InvalidInput(
                        "Only user memories can be created from the Dashboard".into(),
                    ));
                }
                self.create(input, MemoryAuthor::User, now).await?;
                Ok(MemoryResponse::Changed { affected: 1 })
            }
            Update(mut input) => {
                validate_id(&input.id)?;
                validate_content(&input.content, input.sources.as_deref())?;
                input.occurred_at = occurred_at(input.occurred_at)?;
                self.store
                    .update(input, workspace, editor, &now.format(&Rfc3339)?)
                    .await?;
                Ok(MemoryResponse::Changed { affected: 1 })
            }
            Archive(input) => {
                validate_id(&input.id)?;
                self.store
                    .archive(input, workspace, editor, &now.format(&Rfc3339)?)
                    .await?;
                Ok(MemoryResponse::Changed { affected: 1 })
            }
            Link(input) => {
                self.edge(input, true, workspace, editor == MemoryAuthor::User, now)
                    .await
            }
            Unlink(input) => {
                self.edge(input, false, workspace, editor == MemoryAuthor::User, now)
                    .await
            }
        }
    }

    async fn edge(
        &self,
        input: MemoryEdge,
        link: bool,
        workspace: Option<&str>,
        include_user_memories: bool,
        now: OffsetDateTime,
    ) -> Result<MemoryResponse> {
        validate_id(&input.memory_a_id)?;
        validate_id(&input.memory_b_id)?;
        if input.memory_a_id == input.memory_b_id {
            return Err(Error::InvalidInput("a memory cannot link to itself".into()));
        }
        let (a, b) = if input.memory_a_id < input.memory_b_id {
            (input.memory_a_id, input.memory_b_id)
        } else {
            (input.memory_b_id, input.memory_a_id)
        };
        let affected = self
            .store
            .edge(
                &a,
                &b,
                link,
                include_user_memories,
                workspace,
                &now.format(&Rfc3339)?,
            )
            .await?;
        Ok(MemoryResponse::Changed { affected })
    }
}

fn scope<'a>(access: &'a BotAccess, requested: Option<&'a str>) -> Result<Option<&'a str>> {
    validate_optional_id(requested)?;
    match (access.workspace_id.as_deref(), requested) {
        (Some(bound), Some(requested)) if bound != requested => Err(Error::Forbidden),
        (Some(bound), _) => Ok(Some(bound)),
        (None, requested) => Ok(requested),
    }
}

fn search_terms(query: &str) -> Vec<String> {
    let mut terms = pontia_memory::fts::tokens(query);
    terms.sort_unstable();
    terms.dedup();
    terms
}

/// List cursors are `{updated_at}/{id}` of the last memory on the previous page.
fn decode_list_cursor(cursor: &str) -> Result<(&str, &str)> {
    let invalid = || Error::InvalidInput("cursor is invalid".into());
    let (updated_at, id) = cursor.split_once('/').ok_or_else(invalid)?;
    OffsetDateTime::parse(updated_at, &Rfc3339).map_err(|_| invalid())?;
    validate_id(id).map_err(|_| invalid())?;
    Ok((updated_at, id))
}

fn validate_id(id: &str) -> Result<()> {
    if id.trim().is_empty() || id.len() > 256 || id.chars().any(char::is_control) {
        return Err(Error::InvalidInput(
            "IDs must contain 1–256 bytes without control characters".into(),
        ));
    }
    Ok(())
}

fn validate_optional_id(id: Option<&str>) -> Result<()> {
    if let Some(id) = id {
        validate_id(id)?;
    }
    Ok(())
}

fn validate_ids(ids: &[String]) -> Result<()> {
    if ids.is_empty() || ids.len() > 100 {
        return Err(Error::InvalidInput("ids must contain 1–100 IDs".into()));
    }
    for id in ids {
        validate_id(id)?;
    }
    Ok(())
}

fn limit(input: Option<usize>, default: usize, max: usize) -> Result<usize> {
    let limit = input.unwrap_or(default);
    if !(1..=max).contains(&limit) {
        return Err(Error::InvalidInput(format!(
            "limit must be between 1 and {max}"
        )));
    }
    Ok(limit)
}

fn validate_content(content: &str, sources: Option<&str>) -> Result<()> {
    if content.trim().is_empty() || content.len() > 65_536 || content.contains('\0') {
        return Err(Error::InvalidInput(
            "content must be nonblank, at most 65536 bytes and contain no NUL".into(),
        ));
    }
    if sources.is_some_and(|s| s.len() > 16_384 || s.contains('\0')) {
        return Err(Error::InvalidInput(
            "sources must be at most 16384 bytes and contain no NUL".into(),
        ));
    }
    Ok(())
}

fn occurred_at(input: Option<String>) -> Result<Option<String>> {
    input
        .map(|input| {
            let time = OffsetDateTime::parse(&input, &Rfc3339).map_err(|_| {
                Error::InvalidInput("occurred_at must be an RFC 3339 timestamp".into())
            })?;
            Ok(time.to_offset(time::UtcOffset::UTC).format(&Rfc3339)?)
        })
        .transpose()
}
