use pontia_agent_control::client_contract::{
    ClientConfiguration, DetectionContext, DetectionStatus, install::ClientInstaller,
};
use pontia_client_opencode::{configuration::OpenCodeConfiguration, install::OpenCodeInstaller};
use std::{collections::HashMap, fs, path::Path};

#[cfg(unix)]
fn executable(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test]
async fn configuration_detects_only_a_v2_capable_opencode() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let bin = home.join(".opencode/bin");
    fs::create_dir_all(&bin).unwrap();
    executable(
        &bin.join("opencode"),
        r#"if [ "$1" = "--version" ]; then echo 2.4.3; exit 0; fi
if [ "$1" = "service" ] && { [ "$2" = "start" ] || [ "$2" = "status" ]; } && [ "$3" = "--help" ]; then exit 0; fi
exit 2"#,
    );
    let path_bin = root.path().join("path");
    let vars = HashMap::from([
        ("HOME".into(), home.display().to_string()),
        ("PATH".into(), path_bin.display().to_string()),
    ]);
    let pontia = root.path().join("pontia");
    let context = DetectionContext {
        vars: &vars,
        pontia_home: &pontia,
    };
    let configuration = OpenCodeConfiguration;

    assert_eq!(configuration.keys(), ["default"]);
    assert_eq!(
        configuration.presentation("default", &serde_json::json!({})),
        ("OpenCode".into(), "opencode".into())
    );
    assert_eq!(
        configuration
            .detect(&serde_json::json!({}), &context)
            .status,
        DetectionStatus::Detected
    );
    assert_eq!(
        configuration
            .probe_version("default", &context)
            .await
            .unwrap(),
        Some("2.4.3".into())
    );

    fs::create_dir(&path_bin).unwrap();
    executable(
        &path_bin.join("opencode"),
        r#"[ "$1" = "--version" ] && { echo 1.0.0; exit 0; }
exit 2"#,
    );
    assert_eq!(
        configuration
            .probe_version("default", &context)
            .await
            .unwrap(),
        None
    );
}

#[test]
fn installer_reports_supported_distribution_methods_and_native_provenance() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let bin = home.join(".local/bin");
    fs::create_dir_all(&bin).unwrap();
    let vars = HashMap::from([
        ("HOME".into(), home.display().to_string()),
        (
            "PATH".into(),
            root.path().join("path").display().to_string(),
        ),
    ]);
    let pontia = root.path().join("pontia");
    let context = DetectionContext {
        vars: &vars,
        pontia_home: &pontia,
    };

    let spec = OpenCodeInstaller.inspect(&context);

    assert_eq!(
        spec.methods
            .iter()
            .map(|method| method.id.as_str())
            .collect::<Vec<_>>(),
        ["vendor_native", "npm_global", "homebrew"]
    );
    assert!(spec.methods[0].recommended);

    executable(&bin.join("opencode"), "exit 0");
    let spec = OpenCodeInstaller.inspect(&context);
    assert_eq!(
        spec.provenance,
        pontia_agent_control::client_contract::install::InstallProvenance::VendorNative
    );
    assert_eq!(
        OpenCodeInstaller.upgrade_method(&spec).unwrap().id,
        "vendor_native"
    );
    assert_eq!(spec.methods.len(), 1);
    assert_eq!(
        OpenCodeInstaller.latest_url(&context).as_deref(),
        Some("https://opencode.ai/update/api/latest/cli/npm")
    );
}
