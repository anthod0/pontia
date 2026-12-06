use super::*;

#[test]
fn retry_is_a_standalone_command() {
    let cli = Cli::try_parse_from(["pontia-edge", "retry"]).unwrap();
    assert!(matches!(cli.command, Some(Command::Retry)));
    assert!(Cli::try_parse_from(["pontia-edge", "retry", "--ticket", "secret"]).is_err());
}

#[test]
fn update_is_a_standalone_command() {
    let cli = Cli::try_parse_from(["pontia-edge", "update"]).unwrap();
    assert!(matches!(
        cli.command,
        Some(Command::Update { automatic: false })
    ));
    assert!(Cli::try_parse_from(["pontia-edge", "update", "--ticket", "secret"]).is_err());
}

#[test]
fn accepts_auto_update_management_and_the_scheduled_update_invocation() {
    for action in ["enable", "disable", "status"] {
        let cli = Cli::try_parse_from(["pontia-edge", "auto-update", action]).unwrap();
        assert!(matches!(cli.command, Some(Command::AutoUpdate { .. })));
    }
    assert!(Cli::try_parse_from(["pontia-edge", "auto-update"]).is_err());
    assert!(Cli::try_parse_from(["pontia-edge", "auto-update", "unknown"]).is_err());
    let cli = Cli::try_parse_from(["pontia-edge", "update", "--automatic"]).unwrap();
    assert!(matches!(
        cli.command,
        Some(Command::Update { automatic: true })
    ));
}

#[test]
fn init_accepts_edge_and_preview_ports() {
    let base = [
        "pontia-edge",
        "init",
        "--edge-id",
        "0199791c-6600-7000-8000-000000000001",
        "--ticket",
        "ticket",
    ];
    for (extra, port) in [(vec![], None), (vec!["--port", "8443"], Some(8443))] {
        let cli = Cli::try_parse_from(base.into_iter().chain(extra)).unwrap();
        let Some(Command::Init(args)) = cli.command else {
            panic!("expected init")
        };
        assert_eq!(args.port, port);
        assert_eq!(args.preview_ports, None);
    }
    for value in ["off", "20000-20099", "3000-9999,20000-20099"] {
        let cli = Cli::try_parse_from(base.into_iter().chain(["--preview-ports", value])).unwrap();
        let Some(Command::Init(args)) = cli.command else {
            panic!("expected init")
        };
        assert_eq!(args.preview_ports.as_deref(), Some(value));
    }
    for port in ["0", "25", "6000", "65536"] {
        assert!(Cli::try_parse_from(base.into_iter().chain(["--port", port])).is_err());
    }
    for ranges in ["", "80", "20001-20000", "20000,", "8443"] {
        let cli = Cli::try_parse_from(base.into_iter().chain([
            "--port",
            "8443",
            "--preview-ports",
            ranges,
        ]))
        .unwrap();
        let Some(Command::Init(args)) = cli.command else {
            panic!("expected init")
        };
        assert!(PendingInit::from(args).preview_setting().is_err());
    }
}

#[test]
fn command_line_initializes_without_subscriber_agreement_flag() {
    let init = Cli::try_parse_from([
        "pontia-edge",
        "init",
        "--edge-id",
        "0199791c-6600-7000-8000-000000000001",
        "--ticket",
        "pet_v1_example",
    ])
    .unwrap();
    assert!(matches!(init.command, Some(Command::Init(_))));
    assert!(
        Cli::try_parse_from([
            "pontia-edge",
            "init",
            "--edge-id",
            "0199791c-6600-7000-8000-000000000001",
            "--ticket",
            "pet_v1_example",
            "--cloud-origin",
            "https://pontia.example",
        ])
        .is_err()
    );
    assert!(
        Cli::try_parse_from([
            "pontia-edge",
            "init",
            "--edge-id",
            "0199791c-6600-7000-8000-000000000001",
            "--ticket",
            "pet_v1_example",
            "--agree-to-lets-encrypt-subscriber-agreement",
        ])
        .is_err()
    );
    assert!(Cli::try_parse_from(["pontia-edge"]).is_ok());
}

#[test]
fn init_tls_flags_require_a_pair_and_a_domain_on_retry() {
    let base = [
        "pontia-edge",
        "init",
        "--edge-id",
        "0199791c-6600-7000-8000-000000000001",
        "--ticket",
        "ticket",
    ];
    for flag in ["--tls-cert-path", "--tls-key-path"] {
        assert!(Cli::try_parse_from(base.into_iter().chain([flag, "/cert"])).is_err());
    }
    let cli = Cli::try_parse_from(base.into_iter().chain([
        "--tls-cert-path",
        "cert.pem",
        "--tls-key-path",
        "/key",
    ]))
    .unwrap();
    let Some(Command::Init(args)) = cli.command else {
        panic!("expected init")
    };
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("pending-init.json");
    PendingInit::from(args).save(&path).unwrap();
    let pending = PendingInit::read(&path).unwrap();
    let config = root.path().join("config.json");
    assert_eq!(
        initialization::control_tls_paths(&pending, "edge.example.com", &config).unwrap(),
        Some((
            std::env::current_dir().unwrap().join("cert.pem"),
            "/key".into()
        ))
    );
    for host in ["8.8.8.8", "2606:4700:4700::1111"] {
        assert!(initialization::control_tls_paths(&pending, host, &config).is_err());
    }
}
