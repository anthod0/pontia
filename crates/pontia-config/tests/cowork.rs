use pontia_config::{AppConfig, set_cowork_enabled};
use std::{collections::HashMap, fs};

#[test]
fn cowork_changes_round_trip_without_reformatting_config() {
    let home = tempfile::tempdir().unwrap();
    let vars = HashMap::from([("PONTIA_HOME".into(), home.path().display().to_string())]);
    let enabled = || AppConfig::from_vars(&vars).unwrap().cowork.enabled;
    let path = home.path().join("config.toml");
    assert!(!enabled());
    fs::write(&path, "[cowork]\n").unwrap();
    assert!(!enabled());
    set_cowork_enabled(home.path(), true).unwrap();
    assert!(enabled());
    set_cowork_enabled(home.path(), false).unwrap();
    assert!(!enabled());
    for original in [
        "# device\n[cowork] # team\n  enabled   =   false # private\n\n[dashboard]\nsource = 'local'\n",
        "cowork = { enabled  = false } # inline\n",
        "cowork.enabled  = false # dotted\n",
    ] {
        fs::write(&path, original).unwrap();
        set_cowork_enabled(home.path(), true).unwrap();
        assert!(enabled());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original.replace("false", "true")
        );
    }
}
