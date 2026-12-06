#[path = "remote/device_config.rs"]
mod device_config;
#[path = "remote/identity.rs"]
mod identity;
#[path = "remote/registration_api.rs"]
mod registration_api;

use std::{collections::HashMap, fs, io::ErrorKind, path::Path};

use clap::{Args, Subcommand};
use dialoguer::{Confirm, Input, Select};
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::login;
use pontia::terminal;

pub(super) use device_config::planned_device_id;
use device_config::{ensure_device_id, read_device_id, remove_device_id};
use identity::{
    register_new_identity, rotate_registered_identity, stored_identity_matches,
    stored_identity_matches_for_status,
};
use registration_api::{
    REQUEST_TIMEOUT, RegistrationApi, remote_client, uncertain_result, valid_device_handle,
    validate_handle, validate_name,
};

const REMOTE_HELP: &str = "\
Requires 'pontia login'. Changes to remote access restart a running service.

Example:
  pontia remote enable --edge <EDGE_ID> --name \"Workstation\"

For remote access, see https://pontia.dev/docs/remote-access.md\n";

const ENABLE_HELP: &str = "\
The default Edge selection is auto. Use --edge auto or an Edge ID with --name.
An already registered device keeps its name and edge.
Use 'pontia remote edit' to change the name or select another Edge.";

const EDIT_HELP: &str = "\
Prompts for name, handle, and Edge unless --name or --handle is given.
Press Enter to keep each current value. Options change only the supplied fields.
Changing the Edge restarts a running managed service and keeps the Dashboard URL.
Changing the handle invalidates the previous Dashboard URL.";

#[derive(Debug, Args)]
#[command(after_help = REMOTE_HELP)]
pub(crate) struct RemoteCommand {
    #[command(subcommand)]
    command: RemoteCommandKind,
}

#[derive(Debug, Subcommand)]
enum RemoteCommandKind {
    /// List available edges
    #[command(after_help = "Output is JSON.")]
    Edges,
    /// Register this machine as a remote device
    #[command(after_help = ENABLE_HELP)]
    Enable(EnableArgs),
    /// Edit this machine's Cloud device profile
    #[command(after_help = EDIT_HELP)]
    Edit(EditArgs),
    /// Replace the device E2E identity key
    #[command(after_help = "Open browser sessions must reconnect.")]
    RotateKey,
    /// Unregister this machine and disable remote access
    #[command(after_help = "The 'pontia login' credential is kept.")]
    Disable,
}

#[derive(Debug, Default, Args)]
struct EnableArgs {
    /// Use auto or an edge ID from 'pontia remote edges' (requires --name)
    #[arg(long, value_name = "EDGE_ID", requires = "name")]
    edge: Option<String>,
    /// Set the device name (requires --edge)
    #[arg(long, value_name = "DEVICE_NAME", requires = "edge")]
    name: Option<String>,
}

#[derive(Debug, Args)]
struct EditArgs {
    /// Set the device display name
    #[arg(long)]
    name: Option<String>,
    /// Set the Dashboard URL handle: 4-48 of a-z, 0-9, -, _; starts with a letter
    #[arg(long)]
    handle: Option<String>,
}

pub(crate) enum ServiceRestart {
    Required,
    NotRequired,
    ApplyEdge { edge_id: String },
}

pub(crate) async fn run(
    command: RemoteCommand,
    vars: &HashMap<String, String>,
) -> Result<ServiceRestart, String> {
    match command.command {
        RemoteCommandKind::Edges => edges(vars).await.map(|_| ServiceRestart::NotRequired),
        RemoteCommandKind::Enable(args) => enable_with_args(vars, args, None, false)
            .await
            .map(|access| access.restart),
        RemoteCommandKind::Edit(args) => edit(vars, args).await,
        RemoteCommandKind::RotateKey => rotate_key(vars).await.map(|_| ServiceRestart::Required),
        RemoteCommandKind::Disable => disable(vars).await.map(|_| ServiceRestart::Required),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredCredential {
    token: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct Edge {
    id: String,
    name: String,
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum EdgeMode {
    Auto,
    #[default]
    Fixed,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Device {
    pub(crate) id: String,
    #[serde(rename = "device_handle")]
    pub(crate) handle: String,
    pub(crate) name: String,
    pub(crate) edge_id: String,
    pub(crate) edge_name: String,
    #[serde(default)]
    edge_mode: EdgeMode,
    e2e_public_key: String,
    pub(crate) e2e_key_version: u64,
    capability_verification_key: String,
}

impl Device {
    fn edge_selection(&self) -> &str {
        match self.edge_mode {
            EdgeMode::Auto => "auto",
            EdgeMode::Fixed => &self.edge_id,
        }
    }

    fn selection_label(&self) -> String {
        if self.edge_mode == EdgeMode::Auto {
            format!("Auto (currently {})", self.edge_name)
        } else {
            format!("{} ({})", self.edge_name, self.edge_id)
        }
    }
}

pub(crate) struct RemoteAccess {
    pub(crate) device_handle: String,
    pub(crate) restart: ServiceRestart,
}

async fn edges(vars: &HashMap<String, String>) -> Result<(), String> {
    let home = login::pontia_home(vars)?;
    let origin = login::auth_origin(vars)?;
    let credential = read_credential(&home.join("auth.json"), "listing edges for")?;
    let client = remote_client()?;
    let api = RegistrationApi {
        client: &client,
        origin: &origin,
        credential: &credential,
    };
    let edges = api.fetch_edges().await?;
    println!(
        "{}",
        serde_json::to_string_pretty(&edges).map_err(|error| error.to_string())?
    );
    Ok(())
}

pub async fn enable_with_defaults(
    vars: &HashMap<String, String>,
    planned_id: Option<String>,
) -> Result<RemoteAccess, String> {
    enable_with_args(vars, EnableArgs::default(), planned_id, true).await
}

async fn enable_with_args(
    vars: &HashMap<String, String>,
    args: EnableArgs,
    planned_id: Option<String>,
    use_defaults: bool,
) -> Result<RemoteAccess, String> {
    let home = login::pontia_home(vars)?;
    let origin = login::auth_origin(vars)?;
    let credential = read_credential(&home.join("auth.json"), "enabling")?;
    let client = remote_client()?;
    let api = RegistrationApi {
        client: &client,
        origin: &origin,
        credential: &credential,
    };
    let config_path = home.join("config.toml");
    let device_id = ensure_device_id(&config_path, planned_id)?;
    let e2e_config = api.e2e_config().await?;

    if let Some(device) = api.find_device(&device_id).await? {
        let identity_path = home.join("e2e-identity.json");
        if stored_identity_matches(&identity_path, &device)? {
            print_registered(&device, true);
            return remote_access(device, ServiceRestart::NotRequired);
        }
        let device = rotate_registered_identity(&api, &identity_path, device, &e2e_config).await?;
        print_registered(&device, true);
        return remote_access(device, ServiceRestart::Required);
    }

    let mut edges = api.fetch_edges().await?;
    if edges.is_empty() {
        return Err("no edge is currently available for registration".to_string());
    }
    edges.insert(0, auto_edge());
    let (edge, name) = match (args.edge, args.name, use_defaults) {
        (Some(edge_id), Some(name), _) => {
            let edge = edges
                .iter()
                .find(|edge| edge.id == edge_id)
                .ok_or_else(|| {
                    format!("edge {edge_id:?} is not available; use `pontia remote edges`")
                })?;
            (edge, name.trim().to_string())
        }
        (None, None, true) => (&edges[0], default_device_name()?),
        (None, None, false) => {
            let edge = select_edge(&edges, None)?;
            let name = Input::<String>::with_theme(&terminal::theme())
                .with_prompt("Device name")
                .default(default_device_name()?)
                .interact_text()
                .map_err(|error| format!("failed to read the device name: {error}"))?
                .trim()
                .to_string();
            (edge, name)
        }
        _ => return Err("--edge and --name must be provided together".to_string()),
    };
    validate_name(&name)?;

    let device =
        register_new_identity(&api, &home, &device_id, &name, &edge.id, &e2e_config).await?;
    print_registered(&device, false);
    remote_access(device, ServiceRestart::Required)
}

fn default_device_name() -> Result<String, String> {
    let name = hostname::get()
        .map_err(|error| format!("failed to read the local hostname: {error}"))?
        .to_string_lossy()
        .trim()
        .to_string();
    if name.is_empty() {
        return Err(
            "the local hostname is empty; set a device name after fixing the hostname".to_string(),
        );
    }
    Ok(name)
}

pub(crate) enum RegistrationStatus {
    Disabled,
    Missing {
        device_id: String,
    },
    Registered {
        device: Device,
        identity: Result<bool, String>,
    },
}

pub(crate) async fn registration_status(
    vars: &HashMap<String, String>,
) -> Result<RegistrationStatus, String> {
    let home = login::pontia_home(vars)?;
    let Some(device_id) = read_device_id(&home.join("config.toml"))? else {
        return Ok(RegistrationStatus::Disabled);
    };
    let origin = login::auth_origin(vars)?;
    let credential = read_credential(&home.join("auth.json"), "checking")?;
    let client = remote_client()?;
    let api = RegistrationApi {
        client: &client,
        origin: &origin,
        credential: &credential,
    };
    let Some(device) = api.find_device(&device_id).await? else {
        return Ok(RegistrationStatus::Missing { device_id });
    };
    let identity = stored_identity_matches_for_status(&home.join("e2e-identity.json"), &device);
    Ok(RegistrationStatus::Registered { device, identity })
}

async fn edit(vars: &HashMap<String, String>, args: EditArgs) -> Result<ServiceRestart, String> {
    let home = login::pontia_home(vars)?;
    let device_id = read_device_id(&home.join("config.toml"))?
        .ok_or_else(|| "remote access is disabled; run `pontia remote enable` first".to_string())?;
    let parameter_mode = args.name.is_some() || args.handle.is_some();
    let mut name = args.name.map(|value| value.trim().to_string());
    let mut handle = args.handle.map(|value| value.trim().to_string());
    let mut edge_id = None;
    if let Some(value) = &name {
        validate_name(value)?;
    }
    if let Some(value) = &handle {
        validate_handle(value)?;
    }
    let origin = login::auth_origin(vars)?;
    let credential = read_credential(&home.join("auth.json"), "editing")?;
    let client = remote_client()?;
    let api = RegistrationApi {
        client: &client,
        origin: &origin,
        credential: &credential,
    };
    let current = api.find_device(&device_id).await?.ok_or_else(|| {
        "the configured remote device is not registered; run `pontia remote enable`".to_string()
    })?;
    if !parameter_mode {
        name = Some(
            Input::<String>::with_theme(&terminal::theme())
                .with_prompt("Device name")
                .default(current.name.clone())
                .interact_text()
                .map_err(|error| format!("failed to read the device name: {error}"))?
                .trim()
                .to_string(),
        );
        handle = Some(
            Input::<String>::with_theme(&terminal::theme())
                .with_prompt("Device handle")
                .default(current.handle.clone())
                .interact_text()
                .map_err(|error| format!("failed to read the device handle: {error}"))?
                .trim()
                .to_string(),
        );
        validate_name(name.as_deref().unwrap())?;
        validate_handle(handle.as_deref().unwrap())?;
        let mut edges = api.fetch_edges().await?;
        // Keeping the current assignment must remain possible even if its Edge is no longer selectable.
        if !edges.iter().any(|edge| edge.id == current.edge_id) {
            edges.insert(
                0,
                Edge {
                    id: current.edge_id.clone(),
                    name: current.edge_name.clone(),
                },
            );
        }
        edges.insert(0, auto_edge());
        let current_selection = current.edge_selection();
        let selected = select_edge(&edges, Some(current_selection))?;
        if selected.id != current_selection {
            if !stored_identity_matches(&home.join("e2e-identity.json"), &current)? {
                return Err("the local device identity does not match Cloud; run `pontia remote enable` to repair it before changing the Edge".into());
            }
            if !Confirm::with_theme(&terminal::theme())
                .with_prompt(format!(
                    "Change Edge from {} to {} and restart the running service?",
                    current_selection, selected.name
                ))
                .default(false)
                .interact()
                .map_err(|error| format!("failed to confirm the Edge change: {error}"))?
            {
                return Ok(ServiceRestart::NotRequired);
            }
            edge_id = Some(selected.id.clone());
        }
    }
    name = name.filter(|value| value != &current.name);
    handle = handle.filter(|value| value != &current.handle);
    if name.is_none() && handle.is_none() && edge_id.is_none() {
        println!("Device unchanged.");
        return Ok(ServiceRestart::NotRequired);
    }
    let previous_handle = current.handle.clone();
    let device = api.edit_device(&device_id, name.as_deref(), handle.as_deref(), edge_id.as_deref())
            .await.map_err(|error| {
                if let Some(edge) = &edge_id {
                    format!("{error}. The intended Edge was {edge}. Run `pontia remote edit` to check the saved target; if it was saved, run `pontia up` to apply it (or restart an unmanaged pontiad manually).")
                } else { error }
            })?;
    println!("Device profile saved.");
    println!("  Device: {}", device.name);
    println!("  Handle: {}", device.handle);
    println!("  Edge: {}", device.selection_label());
    println!("  Dashboard: {}", dashboard_url(&device.handle));
    if device.handle != previous_handle {
        println!("  The previous Dashboard URL is no longer valid.");
    }
    Ok(match edge_id {
        Some(edge_id) => ServiceRestart::ApplyEdge { edge_id },
        None => ServiceRestart::NotRequired,
    })
}

fn dashboard_url(handle: &str) -> String {
    format!("https://app.pontia.dev/{handle}")
}

pub async fn rotate_key(vars: &HashMap<String, String>) -> Result<(), String> {
    let home = login::pontia_home(vars)?;
    let device_id = read_device_id(&home.join("config.toml"))?
        .ok_or_else(|| "remote access is disabled; run `pontia remote enable` first".to_string())?;
    let origin = login::auth_origin(vars)?;
    let credential = read_credential(&home.join("auth.json"), "rotating the remote identity key")?;
    let client = login::http_client_builder(Client::builder().timeout(REQUEST_TIMEOUT))?
        .build()
        .map_err(|error| {
            format!("failed to create the remote registration HTTP client: {error}")
        })?;
    let api = RegistrationApi {
        client: &client,
        origin: &origin,
        credential: &credential,
    };
    let device = api.find_device(&device_id).await?.ok_or_else(|| {
        "the configured remote device is not registered; run `pontia remote enable`".to_string()
    })?;
    let e2e_config = api.e2e_config().await?;
    let device =
        rotate_registered_identity(&api, &home.join("e2e-identity.json"), device, &e2e_config)
            .await?;
    println!(
        "Device identity key rotated to version {}.",
        device.e2e_key_version
    );
    Ok(())
}

pub async fn disable(vars: &HashMap<String, String>) -> Result<(), String> {
    let home = login::pontia_home(vars)?;
    let config_path = home.join("config.toml");
    let Some(device_id) = read_device_id(&config_path)? else {
        println!("Remote access is already disabled.");
        return Ok(());
    };
    let origin = login::auth_origin(vars)?;
    let credential = read_credential(&home.join("auth.json"), "disabling")?;
    let client = login::http_client_builder(Client::builder().timeout(REQUEST_TIMEOUT))?
        .build()
        .map_err(|error| {
            format!("failed to create the remote registration HTTP client: {error}")
        })?;
    RegistrationApi {
        client: &client,
        origin: &origin,
        credential: &credential,
    }
    .unregister_device(&device_id)
    .await?;
    remove_device_id(&config_path, &device_id)?;
    match fs::remove_file(home.join("e2e-identity.json")) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "remote access was disabled, but the local identity could not be removed: {error}"
            ));
        }
    }
    println!("Remote access disabled.");
    Ok(())
}

fn read_credential(path: &Path, action: &str) -> Result<String, String> {
    let contents = fs::read(path).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            format!("not logged in; run `pontia login` before {action} remote access")
        } else {
            format!("failed to read {}: {error}", path.display())
        }
    })?;
    let stored: StoredCredential = serde_json::from_slice(&contents).map_err(|_| {
        format!(
            "invalid login credential in {}; run `pontia login` again",
            path.display()
        )
    })?;
    login::validate_token(&stored.token).map_err(|_| {
        format!(
            "invalid login credential in {}; run `pontia login` again",
            path.display()
        )
    })?;
    Ok(stored.token)
}

fn auto_edge() -> Edge {
    Edge {
        id: "auto".into(),
        name: "Auto (lowest latency)".into(),
    }
}

fn select_edge<'a>(edges: &'a [Edge], current: Option<&str>) -> Result<&'a Edge, String> {
    let names: Vec<&str> = edges.iter().map(|edge| edge.name.as_str()).collect();
    let selected = Select::with_theme(&terminal::theme())
        .with_prompt("Edge to connect through")
        .items(&names)
        .default(
            edges
                .iter()
                .position(|edge| Some(edge.id.as_str()) == current)
                .unwrap_or(0),
        )
        .interact()
        .map_err(|error| format!("failed to select an Edge: {error}"))?;
    Ok(&edges[selected])
}

fn remote_access(device: Device, restart: ServiceRestart) -> Result<RemoteAccess, String> {
    if !valid_device_handle(&device.handle) {
        return Err(uncertain_result());
    }
    Ok(RemoteAccess {
        device_handle: device.handle,
        restart,
    })
}

fn print_registered(device: &Device, already_registered: bool) {
    let name = &device.name;
    let status = if already_registered {
        "Device already registered"
    } else {
        "Device registered"
    };
    println!("{}", terminal::success(status));
    println!("  {}  {name}", terminal::dim("Name     "));
    println!("  {}  {}", terminal::dim("Device ID"), device.id);
    println!(
        "  {}  {}",
        terminal::dim("Edge     "),
        device.selection_label()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    // Exercise remote configuration directly: successful CLI commands also manage
    // the user's real service, which a temporary PONTIA_HOME does not isolate.
    #[tokio::test]
    async fn disabling_unconfigured_remote_access_does_not_create_configuration() {
        let root = tempdir().unwrap();
        let vars = HashMap::from([("PONTIA_HOME".to_string(), root.path().display().to_string())]);

        disable(&vars).await.unwrap();
        disable(&vars).await.unwrap();

        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn disabling_unconfigured_remote_access_preserves_existing_configuration() {
        let root = tempdir().unwrap();
        let path = root.path().join("config.toml");
        let original = "# existing settings\nbind_addr = '127.0.0.1:9000'\n";
        fs::write(&path, original).unwrap();
        let vars = HashMap::from([("PONTIA_HOME".to_string(), root.path().display().to_string())]);

        disable(&vars).await.unwrap();
        disable(&vars).await.unwrap();

        assert_eq!(fs::read_to_string(path).unwrap(), original);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
