//! Opt-in, loopback-only native observation benchmark for a disposable VM.
use super::tests::disposable_host;
use std::io::copy;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::thread;
use std::time::Instant;

fn usage() -> (u64, u64) {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    let fields: Vec<_> = stat
        .rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .collect();
    let ticks = |index: usize| fields[index].parse::<u64>().unwrap();
    (ticks(11) + ticks(12), ticks(13) + ticks(14))
}

fn rss() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn measure_bytes(listener: TcpListener, port: u16, count: usize) -> (u64, u64) {
    // Count encrypted stream lengths only. No payloads are logged or stored.
    let mut totals = (0, 0);
    for start in (0..count).step_by(4) {
        let mut connections = Vec::new();
        for _ in start..(start + 4).min(count) {
            let (mut client, _) = listener.accept().unwrap();
            let mut guest = TcpStream::connect(("127.0.0.1", port)).unwrap();
            connections.push(thread::spawn(move || {
                let mut inbound = guest.try_clone().unwrap();
                let mut outbound = client.try_clone().unwrap();
                let returning = thread::spawn(move || {
                    let bytes = copy(&mut inbound, &mut outbound).unwrap();
                    let _ = outbound.shutdown(Shutdown::Write);
                    bytes
                });
                let sent = copy(&mut client, &mut guest).unwrap();
                let _ = guest.shutdown(Shutdown::Write);
                (sent, returning.join().unwrap())
            }));
        }
        for connection in connections {
            let (sent, received) = connection.join().unwrap();
            totals.0 += sent;
            totals.1 += received;
        }
    }
    totals
}

#[test]
#[ignore = "requires with-ubuntu-vm.sh and a disposable loopback guest"]
fn live_inventory_profile() {
    let (_dir, store, host, home, env) = disposable_host();
    assert_eq!(host.settings.address, "127.0.0.1");
    let port = host.settings.port;
    let known_hosts = home.path().join(".ssh/known_hosts");
    let known = std::fs::read_to_string(&known_hosts).unwrap();
    let mut hosts = vec![host.clone()];
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let local = listener.local_addr().unwrap().port();
    std::fs::write(
        &known_hosts,
        known.replace(&format!("]:{port} "), &format!("]:{local} ")),
    )
    .unwrap();
    let mut settings = host.settings.clone();
    settings.port = local;
    hosts[0] = store.save(Some(host.id), settings.clone()).unwrap();
    for size in [10, 50, 200] {
        while hosts.len() < size {
            settings.name = format!("Fixture {}", hosts.len());
            hosts.push(store.save(None, settings.clone()).unwrap());
        }
        let socket = listener.try_clone().unwrap();
        let relay = thread::spawn(move || measure_bytes(socket, port, size));
        let before = usage();
        let start = Instant::now();
        let mut peak = rss();
        for chunk in hosts.chunks(4) {
            let current = store.list().unwrap();
            thread::scope(|scope| {
                for target in chunk {
                    let saved = current.iter().find(|h| h.id == target.id).unwrap().clone();
                    let store = &store;
                    let env = &env;
                    scope.spawn(move || {
                        super::observe_system(store, env, saved).unwrap();
                    });
                }
            });
            peak = peak.max(rss());
        }
        let (sent, received) = relay.join().unwrap();
        let elapsed = start.elapsed().as_millis();
        let after = usage();
        // SAFETY: sysconf reads the system clock frequency without pointers.
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        assert!(hz > 0);
        println!("Inventory profile hosts={size} elapsed_ms={elapsed} process_cpu_ms={} child_cpu_ms={} sampled_rss_kib={peak} ssh_sent={sent} ssh_received={received}",
            (after.0 - before.0) * 1000 / hz as u64, (after.1 - before.1) * 1000 / hz as u64);
    }
}
