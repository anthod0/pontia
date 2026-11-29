use std::{collections::HashSet, fs, path::Path};

use sha2::{Digest, Sha256};

const FROZEN_MIGRATIONS: &str = include_str!("frozen_migrations.sha256");
const IMMUTABILITY_NOTICE: &str = "严禁修改或删除已合并的历史迁移文件，请新增编号迁移";

#[test]
fn merged_migrations_are_unchanged() {
    let migrations_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let frozen = FROZEN_MIGRATIONS
        .lines()
        .map(|line| line.split_once("  ").expect("valid frozen migration entry"))
        .collect::<Vec<_>>();
    let frozen_names = frozen.iter().map(|(_, name)| *name).collect::<HashSet<_>>();
    let max_frozen_version = frozen_names
        .iter()
        .map(|name| migration_version(name))
        .max()
        .expect("at least one frozen migration");

    for (expected_hash, name) in frozen {
        let path = migrations_dir.join(name);
        let contents = fs::read(&path).unwrap_or_else(|error| {
            panic!("{IMMUTABILITY_NOTICE}: {name} 不存在或无法读取: {error}")
        });
        let actual_hash = format!("{:x}", Sha256::digest(contents));
        assert_eq!(
            actual_hash, expected_hash,
            "{IMMUTABILITY_NOTICE}: {name} 的 SHA-256 不匹配"
        );
    }

    for entry in fs::read_dir(&migrations_dir).expect("read migrations directory") {
        let entry = entry.expect("read migration directory entry");
        let name = entry.file_name();
        let name = name.to_str().expect("UTF-8 migration filename");
        if name.ends_with(".sql") && !frozen_names.contains(name) {
            assert!(
                migration_version(name) > max_frozen_version,
                "{IMMUTABILITY_NOTICE}: 未冻结的历史迁移 {name}"
            );
        }
    }
}

fn migration_version(name: &str) -> u32 {
    name.split_once('_')
        .expect("migration filename contains an underscore")
        .0
        .parse()
        .expect("migration filename starts with a numeric version")
}
