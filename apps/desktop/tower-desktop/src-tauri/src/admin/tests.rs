use super::*;
use crate::inventory::{Authentication, HostInput};
use std::os::unix::fs::PermissionsExt;

pub(super) fn fixture() -> (tempfile::TempDir, Store, Host) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store {
        directory: dir.path().join("app"),
    };
    let host = store
        .save(
            None,
            HostInput {
                name: "Test".into(),
                address: "example.com".into(),
                username: "admin".into(),
                port: 22,
                tags: Vec::new(),
                maintenance_note: None,
                maintenance_exclusion: None,
                console_url: None,
                jump_host: None,
                maintenance_check: None,
                authentication: Authentication::KeyFile {
                    filename: "id_ed25519".into(),
                },
            },
        )
        .unwrap();
    (dir, store, host)
}
fn snapshot() -> Vec<u8> {
    let mut text = "AT1\tprotocol\t0\tMQ==\n".to_owned();
    for id in SECTION_IDS {
        let (code, output) = match *id {
            "system" => (0, "ID=debian\nVERSION_ID=12\nHostname: fixture"),
            "nftables" => (1, "Operation not permitted"),
            "ufw" => (127, "not installed"),
            "logs" => (124, ""),
            _ => (0, "fixture"),
        };
        text.push_str(&format!("AT1\t{id}\t{code}\t{}\n", STANDARD.encode(output)));
    }
    text.push_str("AT1\tcomplete\t0\tMQ==\n");
    text.into_bytes()
}
#[test]
fn parses_partial_visibility_without_claiming_firewall_success() {
    let value = parse_overview(&snapshot(), false).unwrap();
    assert!(value.supported);
    assert_eq!(
        value
            .sections
            .iter()
            .find(|s| s.id == "nftables")
            .unwrap()
            .status,
        "denied"
    );
    assert_eq!(
        value
            .sections
            .iter()
            .find(|s| s.id == "ufw")
            .unwrap()
            .status,
        "unavailable"
    );
    assert_eq!(
        value
            .sections
            .iter()
            .find(|s| s.id == "logs")
            .unwrap()
            .status,
        "timeout"
    );
    let mut incomplete = snapshot();
    incomplete.truncate(incomplete.len() - 24);
    assert!(parse_overview(&incomplete, false).is_err());
    let mut duplicate = snapshot();
    duplicate.extend_from_slice(b"AT1\tcpu\t0\tMQ==\n");
    assert!(parse_overview(&duplicate, false).is_err());
}
#[test]
fn rejects_shell_and_option_injection_and_unknown_actions() {
    for value in [
        "-root", "user;id", "$(id)", "a b", "a\nb", "../root", "a'", "ROOT",
    ] {
        assert!(action_details(&Action::CreateUser {
            username: value.into()
        })
        .is_err());
    }
    for value in [
        "-a.service",
        "x.service;id",
        "../x.service",
        "x$(id).service",
    ] {
        assert!(action_details(&Action::Service {
            unit: value.into(),
            verb: ServiceVerb::Restart
        })
        .is_err());
    }
    assert!(serde_json::from_str::<Action>(r#"{"kind":"shell","command":"id"}"#).is_err());
    assert!(serde_json::from_str::<Action>(
        r#"{"kind":"inspect","elevated":false,"command":"id"}"#
    )
    .is_err());
    let script = remote_command(&Action::Service {
        unit: "ssh.service".into(),
        verb: ServiceVerb::Disable,
    })
    .unwrap();
    assert!(script.contains("sudo -S"));
    assert!(!script.contains("--now"));
    assert!(script.contains("Only Ubuntu and Debian"));
}
#[test]
fn shell_quoting_round_trips_without_execution() {
    let value = "quote' and $(id); `id`\nnext";
    let output = Command::new("/bin/sh")
        .args(["-c", &format!("printf %s {}", quote(value))])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), value);
    assert!(Command::new("/bin/sh")
        .args([
            "-n",
            "-c",
            &remote_command(&Action::Inspect { elevated: true }).unwrap()
        ])
        .status()
        .unwrap()
        .success());
    for action in [
        Action::CreateUser {
            username: "test_user".into(),
        },
        Action::CreateGroup {
            group: "test_group".into(),
        },
        Action::Membership {
            username: "test_user".into(),
            group: "test_group".into(),
            add: false,
        },
        Action::DeleteUser {
            username: "test_user".into(),
            uid: 1000,
        },
        Action::DeleteGroup {
            group: "test_group".into(),
            gid: 1000,
        },
    ] {
        assert!(remote_command(&action).unwrap_err().contains("Ansible"));
    }
}
#[test]
#[ignore = "requires a disposable cloud-image VM with loopback SSH"]
fn live_linux_read_only_inspection() {
    let (_dir, store, host, _home, environment) = disposable_host();
    let info = system_info(&store, &environment, &host.id).unwrap();
    let info = serde_json::to_value(info).unwrap();
    let result = inspect(&store, &environment, &host.id).unwrap();
    let capabilities = result.capabilities.unwrap();
    assert_eq!(
        capabilities.distro,
        std::env::var("ADMIN_TOWER_EXPECT_DISTRO").unwrap()
    );
    assert!(capabilities.inspect);
    if std::env::var("ADMIN_TOWER_VM_ARCH").as_deref() == Ok("arm64") {
        let system = info["sections"][0]["output"].as_str().unwrap();
        assert!(system.lines().any(|line| line.starts_with("Kernel: ") && line.contains("aarch64")),
            "Missing arm64 kernel evidence: {system}");
        assert!(capabilities.package_updates);
    }
    if capabilities.distro == "rhel" {
        assert!(!capabilities.accounts && !capabilities.services && !capabilities.package_updates
            && !capabilities.reboot && !capabilities.release_upgrade);
        let section = |id: &str| result.sections.iter()
            .find(|s| s.id == id && s.status == "ok" && !s.truncated)
            .unwrap_or_else(|| panic!("Missing complete {id} evidence")).output.as_str();
        let system = section("system");
        let kernel = system.lines().find(|line| line.starts_with("Kernel: Linux ")).unwrap();
        let mode = system.lines().find(|line| matches!(*line,
            "SELinux: Enforcing" | "SELinux: Permissive" | "SELinux: Disabled")).unwrap();
        assert!(section("services").lines().any(|line| line.split_whitespace().take(4)
            .eq(["sshd.service", "loaded", "active", "running"])));
        assert!(section("storage").lines().any(|line| line.split_whitespace().last() == Some("/")));
        assert_eq!(info["health"]["disk"]["complete"], true);
        assert!(info["health"]["failedServices"].is_number());
        println!("Verified {kernel}, {mode}, sshd.service and mounted root on RHEL {}", capabilities.version);
    }
    for section in ["system", "users", "groups", "services", "storage"] {
        assert!(
            result
                .sections
                .iter()
                .any(|entry| entry.id == section && entry.status == "ok"),
            "Missing {section}"
        );
    }
    println!(
        "Verified {}: {}",
        capabilities.distro,
        info["sections"][0]["output"].as_str().unwrap()
    );
}

pub(super) fn disposable_host() -> (
    tempfile::TempDir,
    Store,
    Host,
    tempfile::TempDir,
    Environment,
) {
    let (dir, store, mut host) = fixture();
    let home = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let ssh_dir = home.path().join(".ssh");
    inventory::private_dir(&ssh_dir).unwrap();
    for (variable, name) in [
        ("ADMIN_TOWER_VM_KEY", "id_ed25519"),
        ("ADMIN_TOWER_VM_KNOWN_HOSTS", "known_hosts"),
    ] {
        fs::copy(std::env::var(variable).unwrap(), ssh_dir.join(name)).unwrap();
        fs::set_permissions(ssh_dir.join(name), fs::Permissions::from_mode(0o600)).unwrap();
    }
    host.settings.address = "127.0.0.1".into();
    host.settings.username = std::env::var("ADMIN_TOWER_VM_SSH_USER").unwrap();
    host.settings.port = std::env::var("ADMIN_TOWER_VM_SSH_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let host = store.save(Some(host.id), host.settings).unwrap();
    let environment = Environment {
        home: home.path().to_owned(),
        agent_socket: None,
    };
    (dir, store, host, home, environment)
}

#[test]
#[ignore = "runs native package and reboot maintenance on a disposable Debian VM"]
fn live_linux_debian_maintenance() {
    assert_eq!(
        std::env::var("ADMIN_TOWER_EXPECT_DISTRO").as_deref(),
        Ok("debian")
    );
    let (_dir, store, host, _home, environment) = disposable_host();
    let wait = |check: &mut dyn FnMut() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(900);
        while !check() {
            assert!(
                Instant::now() < deadline,
                "Maintenance did not finish in time"
            );
            std::thread::sleep(Duration::from_secs(1));
        }
    };
    let packages = crate::packages::Packages::default();
    let preview = packages
        .preview(&store, &environment, "Debian VM".into(), vec![host.clone()])
        .unwrap();
    wait(&mut || !packages.latest(&store).unwrap().unwrap().active);
    let run = packages.latest(&store).unwrap().unwrap();
    assert_eq!(run.phase, "review", "{:?}", run.results);
    let plan = run.results[0].plan.as_ref().unwrap();
    assert!(plan.os.contains("Debian"));
    println!(
        "Debian package review: {} eligible, {} deferred",
        plan.packages.len(),
        plan.deferred.len()
    );
    if std::env::var_os("ADMIN_TOWER_VM_APPLY").is_none() {
        return;
    }
    assert!(
        !plan.packages.is_empty(),
        "Expected an eligible reviewed update on this acceptance guest"
    );
    packages
        .apply(&store, &environment, &preview.id, None, None, None)
        .unwrap();
    wait(&mut || !packages.latest(&store).unwrap().unwrap().active);
    let run = packages.latest(&store).unwrap().unwrap();
    assert_eq!(run.results[0].state, "successful", "{:?}", run.results);
    for package in &plan.packages {
        let version = run.results[0].installed_versions[&package.name].as_ref().unwrap();
        assert_eq!(version, &package.to_version);
        println!("Verified {} {} -> {}", package.name, package.from_version, version);
    }
    assert!(plan.packages.iter().any(|pkg| pkg.name.split(':').next() == Some("admin-tower-rehearsal")
        && pkg.from_version == "1.0" && pkg.to_version == "2.0"));
    let reboots = crate::reboots::Reboots::default();
    let preview = reboots
        .preview(&store, &environment, "Debian VM".into(), vec![host])
        .unwrap();
    wait(&mut || !reboots.latest(&store).unwrap().unwrap().active);
    let run = reboots.latest(&store).unwrap().unwrap();
    assert_eq!(run.phase, "review", "{:?}", run.results);
    reboots
        .apply(&store, &environment, &preview.id, None, None)
        .unwrap();
    wait(&mut || !reboots.latest(&store).unwrap().unwrap().active);
    let run = reboots.latest(&store).unwrap().unwrap();
    assert_eq!(run.results[0].state, "successful", "{:?}", run.results);
    assert_ne!(
        run.results[0].boot_id,
        run.results[0].observed_boot.as_ref().unwrap().boot_id
    );
    println!("SSH restored after Debian reboot {} -> {}", run.results[0].boot_id,
        run.results[0].observed_boot.as_ref().unwrap().boot_id);
}

#[test]
#[ignore = "installs and boots an Ubuntu kernel in a disposable loopback VM"]
fn live_linux_ubuntu_kernel() {
    assert_eq!(
        std::env::var("ADMIN_TOWER_EXPECT_DISTRO").as_deref(),
        Ok("ubuntu")
    );
    let (_dir, store, host, _home, environment) = disposable_host();
    let wait = |check: &mut dyn FnMut() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(900);
        while !check() {
            assert!(
                Instant::now() < deadline,
                "Kernel maintenance did not finish in time"
            );
            std::thread::sleep(Duration::from_secs(1));
        }
    };
    let packages = crate::packages::Packages::default();
    let preview = packages
        .preview_mode(
            &store,
            &environment,
            "Ubuntu kernel VM".into(),
            vec![host.clone()],
            true,
        )
        .unwrap();
    wait(&mut || !packages.latest(&store).unwrap().unwrap().active);
    let run = packages.latest(&store).unwrap().unwrap();
    assert_eq!(run.phase, "review", "{:?}", run.results);
    let plan = run.results[0].plan.as_ref().unwrap();
    assert!(plan.kernel);
    assert!(plan.boot_free_mi_b.unwrap() >= 512);
    let target = plan
        .boot_target
        .clone()
        .expect("The VM needs a newer Ubuntu kernel candidate");
    println!("Approved kernel {target}: {:?}", plan.packages);
    packages
        .apply(&store, &environment, &preview.id, None, None, None)
        .unwrap();
    wait(&mut || !packages.latest(&store).unwrap().unwrap().active);
    let run = packages.latest(&store).unwrap().unwrap();
    assert_eq!(run.results[0].state, "successful", "{:?}", run.results);
    assert!(run.results[0].reboot_required);
    let before =
        serde_json::to_value(system_info(&store, &environment, &host.id).unwrap()).unwrap();
    assert_ne!(before["kernelInventory"]["running"], target);
    println!("Installed reviewed kernel without rebooting.");
    let reboots = crate::reboots::Reboots::default();
    let preview = reboots
        .preview_with_kernel(
            &store,
            &environment,
            "Ubuntu kernel reboot".into(),
            vec![host],
            Some(target.clone()),
        )
        .unwrap();
    wait(&mut || !reboots.latest(&store).unwrap().unwrap().active);
    let run = reboots.latest(&store).unwrap().unwrap();
    assert_eq!(run.phase, "review", "{:?}", run.results);
    reboots
        .apply(&store, &environment, &preview.id, None, None)
        .unwrap();
    wait(&mut || !reboots.latest(&store).unwrap().unwrap().active);
    let run = reboots.latest(&store).unwrap().unwrap();
    assert_eq!(run.results[0].state, "successful", "{:?}", run.results);
    assert_eq!(
        run.results[0]
            .observed_boot
            .as_ref()
            .unwrap()
            .kernel
            .as_deref(),
        Some(target.as_str())
    );
    println!("Verified new boot with the approved kernel {target}.");
}

#[test]
fn capabilities_distinguish_ubuntu_debian_and_unsupported_writes() {
    let ubuntu = capabilities("ID=ubuntu\nVERSION_ID=\"24.04\"\nID_LIKE=debian");
    assert!(ubuntu.package_updates && ubuntu.reboot && ubuntu.release_upgrade);
    assert!(!capabilities("ID=debian").accounts);
    assert!(!capabilities("ID=debian\nVERSION_ID=14").package_updates);
    assert!(!capabilities("ID=ubuntu\nVERSION_ID=26.04").release_upgrade);
    let debian = capabilities("ID=\"debian\"\nVERSION_ID=12");
    assert_eq!(debian.version, "12");
    assert!(debian.inspect && debian.accounts && debian.services && !debian.release_upgrade);
    let other = capabilities("ID=fedora\nID_LIKE=ubuntu");
    assert!(other.inspect && !other.accounts && !other.reboot);
}

#[test]
fn reviews_expire_and_are_bound_to_host_settings() {
    let (dir, store, host) = fixture();
    let environment = Environment {
        home: dir.path().to_owned(),
        agent_socket: None,
    };
    let review = review(
        &store,
        &environment,
        &host.id,
        Action::Inspect { elevated: false },
    )
    .unwrap();
    let mut request = request(&store, &review.id).unwrap();
    assert!(ensure_current(&store, &request).is_ok());
    request.created_at = now() - REVIEW_TTL - 1;
    assert!(ensure_current(&store, &request)
        .unwrap_err()
        .contains("expired"));
    request.created_at = now();
    let mut settings = host.settings;
    settings.port = 2222;
    store.save(Some(host.id), settings).unwrap();
    assert!(ensure_current(&store, &request)
        .unwrap_err()
        .contains("changed"));
    assert_eq!(
        fs::metadata(jobs_dir(&store).unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(
            jobs_dir(&store)
                .unwrap()
                .join(format!("{}.request", review.id))
        )
        .unwrap()
        .permissions()
        .mode()
            & 0o777,
        0o600
    );
}
#[test]
fn claims_and_host_locks_prevent_duplicate_execution() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("claim");
    claim(&path).unwrap();
    assert!(claim(&path).is_err());
    let path = dir.path().join("host.lock");
    let guard = HostLock::acquire(&path).unwrap();
    assert!(HostLock::acquire(&path).is_err());
    drop(guard);
    assert!(HostLock::acquire(&path).is_ok());
}
#[test]
fn local_read_only_collector_produces_complete_snapshot() {
    let output = Command::new("/bin/sh")
        .args(["-c", COLLECTOR])
        .output()
        .unwrap();
    assert!(output.status.success());
    let snapshot = parse_overview(&output.stdout, false).unwrap();
    assert_eq!(snapshot.sections.len(), SECTION_IDS.len());
    assert!(!COLLECTOR.contains("/etc/shadow"));
    assert!(!COLLECTOR.contains("ps aux"));
}

#[test]
fn terminal_input_disables_echo_and_restores_original_state() {
    use std::os::fd::FromRawFd;
    let mut master = -1;
    let mut slave = -1;
    // SAFETY: openpty initializes two descriptors and the remaining pointers are optional.
    assert_eq!(
        unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
            )
        },
        0
    );
    // SAFETY: openpty succeeded and each descriptor is transferred exactly once.
    let _master = unsafe { File::from_raw_fd(master) };
    let slave = unsafe { File::from_raw_fd(slave) };
    let flags = || {
        let mut settings = std::mem::MaybeUninit::uninit();
        // SAFETY: settings is writable and the slave descriptor is live.
        assert_eq!(
            unsafe { libc::tcgetattr(slave.as_raw_fd(), settings.as_mut_ptr()) },
            0
        );
        unsafe { settings.assume_init() }.c_lflag
    };
    let original = flags();
    assert_ne!(original & libc::ECHO, 0);
    let guard = HiddenInput::from_terminal(slave.try_clone().unwrap()).unwrap();
    assert_eq!(flags() & libc::ECHO, 0);
    drop(guard);
    assert_eq!(flags(), original);
}

#[test]
fn hostname_validation_and_ansible_only_dispatch() {
    for hostname in [
        "",
        "-option",
        "a..b",
        "a;id",
        "$(id)",
        "a b",
        "a\nb",
        "a_",
        "a.",
        "UPPER",
        &"a".repeat(65),
    ] {
        assert!(action_details(&Action::SetHostname {
            hostname: hostname.into()
        })
        .is_err());
    }
    let action = Action::SetHostname {
        hostname: "web-01.example.com".into(),
    };
    assert!(action_details(&action)
        .unwrap()
        .1
        .contains("ansible.builtin.hostname"));
    assert!(remote_command(&action).unwrap_err().contains("Ansible"));
}

#[test]
fn hostname_preflight_dispatch_and_verification() {
    let (_dir, _store, host) = fixture();
    let mut dispatched = false;
    let mut calls = Vec::new();
    let overview = execute_hostname(&host, "web-01", &mut dispatched, &mut |module, args| {
        calls.push((module.to_owned(), args));
        Ok(match module {
            "ansible.builtin.setup" => {
                serde_json::json!({"ansible_facts": {"ansible_distribution": "Ubuntu"}})
            }
            "ansible.builtin.hostname" => serde_json::json!({"changed": true}),
            "ansible.builtin.command" => serde_json::json!({"stdout": "web-01\n"}),
            _ => panic!("unexpected module"),
        })
    })
    .unwrap();
    assert!(dispatched);
    assert_eq!(calls.len(), 3);
    assert_eq!(
        calls[1].1,
        serde_json::json!({"name": "web-01", "use": "systemd"})
    );
    assert_eq!(overview.sections[0].output, "Hostname: web-01");
    let mut dispatched = false;
    assert!(
        execute_hostname(&host, "web-01", &mut dispatched, &mut |module, _| {
            assert_eq!(module, "ansible.builtin.setup");
            Ok(serde_json::json!({"ansible_facts": {"ansible_distribution": "Other"}}))
        })
        .is_err()
    );
    assert!(!dispatched);
    assert!(
        execute_hostname(&host, "web-01", &mut dispatched, &mut |module, _| {
            Ok(if module == "ansible.builtin.setup" {
                serde_json::json!({"ansible_facts": {"ansible_distribution": "Ubuntu"}})
            } else {
                serde_json::json!({"stdout": "old-name"})
            })
        })
        .unwrap_err()
        .contains("verified")
    );
    assert!(dispatched);
}
#[test]
fn journal_filters_combine_as_literal_arguments() {
    let mut filter = super::JournalFilter {
        unit: Some("example.service".into()),
        minutes: 15,
        priority: Some(3),
        text: "literal [a]+".into(),
    };
    let args = super::journal_args(&filter).unwrap();
    assert!(args.contains(&"--since=-15min".into()));
    assert!(args.contains(&"--unit=example.service".into()));
    assert!(args.contains(&"--priority=3".into()));
    assert!(args.contains(&r"--grep=literal \[a\]\+".into()));
    filter.unit = Some("--no-pager".into());
    assert!(super::journal_args(&filter).is_err());
}

#[test]
fn failure_evidence_limits_unit_fields_and_journal() {
    let source = include_str!("evidence.py").split("if __name__").next().unwrap();
    let test = r#"
calls = []
def fixture(label, args):
    calls.append(args)
    return dict(label=label, available=True, text="LoadState=loaded\nResult=exit-code\nExecMainStatus=3\nNRestarts=0\nStateChangeTimestamp=Monday\nExtra=private")
probe = fixture
status, journal = evidence("failure", "example.service")
assert "Exit status or signal: 3" in status["text"]
assert "Restarts: 0" in status["text"] and "Monday" in status["text"]
assert "private" not in status["text"]
assert calls[0][-2:] == ["--", "example.service"]
assert {"--priority=warning", "--lines=40", "--since=24 hours ago", "--unit=example.service"} <= set(calls[1])
"#;
    assert!(std::process::Command::new("python3")
        .args(["-c", &format!("{source}\n{test}")])
        .status()
        .unwrap()
        .success());
}

#[test]
fn diagnostic_evidence_fixtures() {
    let source = include_str!("evidence.py").split("if __name__").next().unwrap();
    let tests = include_str!("evidence_tests.py");
    assert!(std::process::Command::new("python3")
        .args(["-c", &format!("{source}\n{tests}")])
        .status()
        .unwrap()
        .success());
}

#[test]
fn certificates_are_limited_to_the_selected_saved_service() {
    let (_dir, _store, mut host) = fixture();
    let target = "https://service.example:8443/health";
    assert!(certificate_target(&host, Some(target)).is_err());
    host.settings.maintenance_check = Some(crate::maintenance_health::Check::Http { target: target.into() });
    assert!(certificate_target(&host, Some(target)).is_ok());
    assert!(certificate_target(&host, Some("https://other.example")).is_err());
    assert!(certificate_target(&host, None).is_err());
}

#[test]
#[ignore = "requires a disposable Debian 12 guest with pinned loopback SSH"]
fn live_debian_readiness() {
    let (_dir, _store, mut host, _home, env) = disposable_host();
    for (unit, expected) in [("ssh.service", true), ("admin-tower-absent.service", false)] {
        host.settings.maintenance_check = Some(crate::maintenance_health::Check::Service {
            target: unit.into(),
        });
        let result = serde_json::to_value(crate::upgrade_readiness::assess(&host, &env)).unwrap();
        println!("{}", result["checks"]);
        assert_eq!(result["state"], "blocked");
        assert_eq!(result["target"], "Debian 13 (trixie)");
        assert_eq!(result["checks"]["upgrade target"], "review-only");
        assert_eq!(result["checks"]["APT repositories"], "blocked");
        assert!(result["issues"].to_string().contains("bookworm-backports"));
        assert_eq!(result["checks"]["free space"], "passed");
        assert_eq!(result["checks"]["workload"] == "passed", expected);
    }
}
