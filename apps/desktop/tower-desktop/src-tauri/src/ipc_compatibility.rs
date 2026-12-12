use crate::{inventory::Store, packages, reboots, release_upgrades};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const ID: &str = "10000000-0000-4000-8000-000000000001";

fn profile_file(root: &Path, name: &str, value: &Value) {
    let mut temporary = tempfile::NamedTempFile::new_in(root).unwrap();
    write!(&mut temporary, "{value}").unwrap();
    temporary.persist(root.join(name)).unwrap();
}

fn fixture_host() -> Value {
    json!({
        "id": ID, "settings": {
            "name": "Legacy fixture", "address": "fixture.example.net", "username": "operator",
            "port": 22, "authentication": {"kind": "keyFile", "filename": "identity"}
        }
    })
}

fn wire(value: impl Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

#[test]
fn legacy_profile_and_interrupted_journals_keep_the_ipc_contract() {
    let root = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let store = Store {
        directory: root.path().to_path_buf(),
    };
    let host = fixture_host();
    profile_file(
        root.path(),
        "hosts.json",
        &json!({"version": 1, "hosts": [host.clone()]}),
    );
    assert_eq!(wire(store.list().unwrap()), json!([host.clone()]));
    assert!(store.groups().unwrap().is_empty());

    let interrupted = json!({
        "id": ID, "targetLabel": "Legacy fixture", "phase": "apply", "active": true,
        "stopRequested": false,
        "results": [{"host": host.clone(), "state": "running", "message": "", "plan": null, "rebootRequired": false}]
    });
    let mut pkg = interrupted.clone();
    pkg["results"][0]["digest"] = json!("");
    profile_file(root.path(), "package-updates.json", &pkg);
    let mut reboot = interrupted;
    reboot["results"][0]["bootId"] = json!("");
    profile_file(root.path(), "reboots.json", &reboot);
    for observed in [
        wire(
            packages::Packages::default()
                .latest(&store)
                .unwrap()
                .unwrap(),
        ),
        wire(reboots::Reboots::default().latest(&store).unwrap().unwrap()),
    ] {
        assert_eq!(observed["id"], ID);
        assert_eq!(observed["phase"], "finished");
        assert_eq!(observed["active"], false);
        assert_eq!(observed["stopRequested"], true);
        assert_eq!(observed["results"][0]["host"], host);
        assert_eq!(observed["results"][0]["state"], "unknown");
    }

    profile_file(
        root.path(),
        "release-upgrade.json",
        &json!({
            "id": ID, "host": host.clone(), "current": "Ubuntu 24.04.5 LTS", "target": "26.04.1 LTS",
            "approvedAt": 0, "state": "unknown", "message": "Review recovery.", "logs": "old live logs"
        }),
    );
    let observed = wire(release_upgrades::latest(&store).unwrap().unwrap());
    assert_eq!(observed["id"], ID);
    assert_eq!(observed["state"], "unknown");
    assert_eq!(observed["host"], host);
    assert_eq!(observed["connectionLost"], false);
    assert_eq!(observed["recoveryRequired"], false);
    assert_eq!(observed["logs"], "");
}

#[test]
fn typed_maintenance_fixture_matches_native_requests_and_responses() {
    fn contains(actual: &Value, expected: &Value) {
        match expected {
            Value::Object(fields) => {
                for (key, value) in fields {
                    contains(
                        actual.get(key).unwrap_or_else(|| panic!("missing {key}")),
                        value,
                    );
                }
            }
            Value::Array(items) => {
                assert_eq!(actual.as_array().unwrap().len(), items.len());
                for (index, item) in items.iter().enumerate() {
                    contains(&actual[index], item);
                }
            }
            _ => assert_eq!(actual, expected),
        }
    }

    let source =
        include_str!("../../../../web/tower-ui/src/app/automation/maintenance-contract.spec.ts");
    let fixture: Value = serde_json::from_str(
        source
            .split_once("const contract = ")
            .unwrap()
            .1
            .split_once(" satisfies ")
            .unwrap()
            .0,
    )
    .unwrap();
    let targets: crate::inventory::AutomationTargets =
        serde_json::from_value(fixture["targets"].clone()).unwrap();
    assert_eq!(targets.host_ids, [ID]);
    assert!(targets.group_ids.is_empty());
    let expected = &fixture["run"];
    let mut pkg = expected.clone();
    pkg["results"][0]["digest"] = json!("");
    let mut reboot = expected.clone();
    reboot["results"][0]["bootId"] = json!("");
    contains(
        &wire(serde_json::from_value::<packages::Run>(pkg).unwrap()),
        expected,
    );
    contains(
        &wire(serde_json::from_value::<reboots::Run>(reboot).unwrap()),
        expected,
    );
}
