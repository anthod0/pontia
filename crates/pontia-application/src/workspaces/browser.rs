use pontia_agent_control::workspaces::WorkspaceService;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use nucleo_matcher::{
    Config, Matcher,
    pattern::{AtomKind, CaseMatching, Normalization, Pattern},
};
use sqlx::SqlitePool;

use pontia_config::{FilePickerConfig, WorkspaceBrowserConfig, WorkspaceRootConfig};
use pontia_core::error::{Error, Result};
use pontia_storage_sqlite::repositories::workspaces::SqliteWorkspaceRepository;

use super::{
    FilePickerFileView, FilePickerResultView, RegisterWorkspaceRequest,
    WorkspaceDirectoryEntryView, WorkspaceDirectoryListingView, WorkspaceRootView,
    path_policy::{canonical_root, resolve_relative_path, should_skip_directory},
};
use pontia_agent_control::WorkspaceView;
use pontia_agent_control::workspaces::availability::path_to_api_relative;

#[derive(Clone)]
pub struct WorkspaceBrowserService {
    changes: pontia_agent_control::ControlChanges,
    pool: SqlitePool,
    config: WorkspaceBrowserConfig,
    file_picker: FilePickerConfig,
}

impl WorkspaceBrowserService {
    pub fn new(
        pool: SqlitePool,
        config: WorkspaceBrowserConfig,
        changes: pontia_agent_control::ControlChanges,
    ) -> Self {
        Self {
            pool,
            config,
            changes,
            file_picker: FilePickerConfig::default(),
        }
    }

    pub fn with_file_picker(
        pool: SqlitePool,
        config: WorkspaceBrowserConfig,
        changes: pontia_agent_control::ControlChanges,
        file_picker: FilePickerConfig,
    ) -> Self {
        Self {
            pool,
            config,
            changes,
            file_picker,
        }
    }

    pub async fn list_roots(&self) -> Vec<WorkspaceRootView> {
        self.config
            .roots
            .iter()
            .map(|root| match std::fs::canonicalize(&root.path) {
                Ok(path) if path.is_dir() => WorkspaceRootView {
                    root_id: root.root_id.clone(),
                    label: root.label.clone(),
                    canonical_path: Some(path.display().to_string()),
                    state: "available".to_string(),
                },
                Ok(path) => WorkspaceRootView {
                    root_id: root.root_id.clone(),
                    label: root.label.clone(),
                    canonical_path: Some(path.display().to_string()),
                    state: "unavailable".to_string(),
                },
                Err(_) => WorkspaceRootView {
                    root_id: root.root_id.clone(),
                    label: root.label.clone(),
                    canonical_path: None,
                    state: "unavailable".to_string(),
                },
            })
            .collect()
    }

    pub async fn list_entries(
        &self,
        root_id: &str,
        relative_path: &str,
    ) -> Result<WorkspaceDirectoryListingView> {
        let root = self.root(root_id)?;
        let root_path = canonical_root(root)?;
        let requested_path = resolve_relative_path(&root_path, relative_path)?;
        if !requested_path.is_dir() {
            return Err(Error::NotFound(format!(
                "directory {relative_path:?} not found under workspace root {root_id}"
            )));
        }

        let mut entries = Vec::new();
        let mut warnings = Vec::new();
        let workspace_paths: HashSet<PathBuf> = SqliteWorkspaceRepository::new(self.pool.clone())
            .list_workspaces()
            .await?
            .into_iter()
            .map(|workspace| PathBuf::from(workspace.canonical_path))
            .collect();
        let mut dir_entries = std::fs::read_dir(&requested_path)
            .map_err(Error::Io)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Error::Io)?;
        dir_entries.sort_by_key(|entry| entry.file_name());

        for entry in dir_entries {
            let name = entry.file_name().to_string_lossy().to_string();
            if should_skip_directory(&name) {
                continue;
            }
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(err) => {
                    warnings.push(format!("failed to inspect {name}: {err}"));
                    continue;
                }
            };
            if !file_type.is_dir() || file_type.is_symlink() {
                continue;
            }
            let child = entry.path();
            let entry_relative = child
                .strip_prefix(&root_path)
                .map_err(|_| Error::Domain("directory escaped workspace root".to_string()))?;
            let path = path_to_api_relative(entry_relative);
            let is_workspace = workspace_paths.contains(&child);
            entries.push(WorkspaceDirectoryEntryView {
                name,
                path,
                kind: "directory".to_string(),
                is_workspace,
            });
        }

        let normalized_relative = if relative_path.trim().is_empty() {
            String::new()
        } else {
            path_to_api_relative(
                requested_path
                    .strip_prefix(&root_path)
                    .map_err(|_| Error::Domain("directory escaped workspace root".to_string()))?,
            )
        };
        let parent_path = Path::new(&normalized_relative)
            .parent()
            .map(path_to_api_relative)
            .filter(|path| path != &normalized_relative);

        Ok(WorkspaceDirectoryListingView {
            root_id: root_id.to_string(),
            path: normalized_relative,
            canonical_path: requested_path.display().to_string(),
            parent_path,
            entries,
            warnings,
        })
    }

    pub async fn pick_files(
        &self,
        workspace_id: &str,
        query: &str,
        limit: Option<usize>,
    ) -> Result<FilePickerResultView> {
        let root_path =
            super::accessible_workspace_path(&self.pool, &self.config, workspace_id).await?;
        let home = std::env::home_dir().and_then(|path| path.canonicalize().ok());
        search_files(&root_path, home.as_deref(), &self.file_picker, query, limit)
    }

    pub async fn register_workspace(
        &self,
        request: RegisterWorkspaceRequest,
    ) -> Result<WorkspaceView> {
        WorkspaceService::new(self.pool.clone(), self.config.clone(), self.changes.clone())
            .register(request, None)
            .await
    }

    fn root(&self, root_id: &str) -> Result<&WorkspaceRootConfig> {
        self.config
            .roots
            .iter()
            .find(|root| root.root_id == root_id)
            .ok_or_else(|| Error::NotFound(format!("workspace root {root_id} not found")))
    }
}

fn search_files(
    root_path: &Path,
    home: Option<&Path>,
    config: &FilePickerConfig,
    query: &str,
    limit: Option<usize>,
) -> Result<FilePickerResultView> {
    let normalized_query = query.trim().trim_start_matches('@').trim();
    let included_home = home.filter(|home| home.starts_with(root_path));
    if (included_home.is_some() && normalized_query.is_empty())
        || !config.enabled
        || query.chars().count() < config.min_query_chars
    {
        return Ok(FilePickerResultView {
            files: Vec::new(),
            truncated: false,
            warnings: Vec::new(),
        });
    }
    let mut override_builder = ignore::overrides::OverrideBuilder::new(root_path);
    for glob in &config.ignore_globs {
        override_builder.add(&format!("!{glob}")).map_err(|err| {
            Error::Domain(format!("invalid file_picker ignore_glob {glob:?}: {err}"))
        })?;
    }
    let overrides = override_builder
        .build()
        .map_err(|err| Error::Domain(format!("invalid file_picker ignore_globs: {err}")))?;

    let mut walker = ignore::WalkBuilder::new(root_path);
    walker
        .hidden(!config.include_hidden)
        .git_ignore(config.respect_gitignore)
        .ignore(config.respect_ignore_files)
        .git_exclude(config.respect_git_exclude)
        .follow_links(config.follow_symlinks)
        .overrides(overrides);

    let candidate_limit = config.max_candidates.max(1);
    let result_limit = limit
        .unwrap_or(config.max_results)
        .min(config.max_results)
        .max(1);
    let started = std::time::Instant::now();
    let timeout = std::time::Duration::from_millis(config.timeout_ms);
    let mut warnings = Vec::new();
    let mut candidates = Vec::<FilePickerFileView>::new();
    let mut truncated = false;

    let mut visit = |entry: std::result::Result<ignore::DirEntry, ignore::Error>| {
        if started.elapsed() > timeout {
            truncated = true;
            warnings.push(
                "file picker search timed out before scanning the whole workspace".to_string(),
            );
            return ignore::WalkState::Quit;
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                warnings.push(err.to_string());
                return ignore::WalkState::Continue;
            }
        };
        let Some(file_type) = entry.file_type() else {
            return ignore::WalkState::Continue;
        };
        if !file_type.is_file() && !file_type.is_dir() {
            return ignore::WalkState::Continue;
        }
        let path = entry.path();
        let relative = match path.strip_prefix(root_path) {
            Ok(relative) => path_to_api_relative(relative),
            Err(_) => return ignore::WalkState::Continue,
        };
        if relative.is_empty() {
            return ignore::WalkState::Continue;
        }
        let kind = if file_type.is_dir() {
            "directory"
        } else {
            "file"
        }
        .to_string();
        let name = Path::new(&relative)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&relative)
            .to_string();
        candidates.push(FilePickerFileView {
            path: relative,
            name,
            kind,
        });
        if candidates.len() >= candidate_limit {
            truncated = true;
            return ignore::WalkState::Quit;
        }
        ignore::WalkState::Continue
    };
    if let Some(home) = included_home {
        let protected = [
            "Desktop",
            "Documents",
            "Downloads",
            "Movies",
            "Music",
            "Pictures",
            "Library",
        ]
        .map(|name| home.join(name));
        // The parallel walker filters children before opening their directories.
        // The serial walker's filter runs after read_dir.
        walker
            .threads(1)
            .follow_links(false)
            .filter_entry(move |entry| !protected.iter().any(|path| entry.path() == path));
        let visitor = std::sync::Mutex::new(visit);
        walker
            .build_parallel()
            .run(|| Box::new(|entry| visitor.lock().unwrap()(entry)));
    } else {
        for entry in walker.build() {
            if visit(entry) == ignore::WalkState::Quit {
                break;
            }
        }
    }

    let pattern = Pattern::new(
        normalized_query,
        CaseMatching::Smart,
        Normalization::Smart,
        AtomKind::Fuzzy,
    );
    let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
    let files = pattern
        .match_list(candidates, &mut matcher)
        .into_iter()
        .take(result_limit)
        .map(|(entry, _)| entry)
        .collect();

    Ok(FilePickerResultView {
        files,
        truncated,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_search_skips_personal_folders_until_one_is_selected_as_workspace() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        for folder in [
            "Desktop",
            "Documents",
            "Downloads",
            "Movies",
            "Music",
            "Pictures",
            "Library",
            "project/Documents",
        ] {
            let path = home.join(folder);
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("needle.txt"), "").unwrap();
        }
        let config = FilePickerConfig {
            follow_symlinks: true,
            ..Default::default()
        };
        #[cfg(unix)]
        std::os::unix::fs::symlink(home.join("Music"), home.join("alias")).unwrap();
        for root in [temp.path(), home.as_path()] {
            let empty = search_files(root, Some(&home), &config, " @ ", None).unwrap();
            assert!(empty.files.is_empty());
            assert!(!empty.truncated);
            let result = search_files(root, Some(&home), &config, "needle", None).unwrap();
            assert!(result.warnings.is_empty());
            assert_eq!(result.files.len(), 1);
            assert_eq!(
                result.files[0].path,
                home.join("project/Documents/needle.txt")
                    .strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .unwrap()
            );
        }
        let result = search_files(&home.join("Documents"), Some(&home), &config, "", None).unwrap();
        assert_eq!(result.files.len(), 1);
        assert_eq!(result.files[0].path, "needle.txt");
    }
}
