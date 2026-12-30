#![cfg(target_os = "linux")]

#[path = "../vendor/tauri-plugin-single-instance/src/platform_impl/launch.rs"]
mod launch;

use dbus::blocking::Connection;
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

struct PrivateBus(Child);

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn linux_launch_accepts_requests_while_starting_and_during_a_slow_callback() {
    // Connect by address so the test never contacts a user's running player.
    let mut daemon = PrivateBus(
        Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut address = String::new();
    BufReader::new(daemon.0.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    let server = Connection::new_address(address.trim()).unwrap();
    let client = Connection::new_address(address.trim()).unwrap();
    let proxy = client.with_proxy(
        server.unique_name().to_string(),
        "/launch",
        Duration::from_secs(3),
    );
    let (ready, initialized) = mpsc::channel();
    let (received, calls) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    launch::listen(&server, "/launch".into(), initialized, move |args, cwd| {
        let first = args[1] == "first.wav";
        received.send((args, cwd)).unwrap();
        if first {
            gate.recv_timeout(Duration::from_secs(10)).unwrap();
        }
    })
    .unwrap();
    let (stop, stopped) = mpsc::channel();
    let dispatch = std::thread::spawn(move || {
        while stopped.try_recv() == Err(mpsc::TryRecvError::Empty) {
            server.process(Duration::from_millis(50)).unwrap();
        }
    });
    let send = |path: &str| -> Result<(), dbus::Error> {
        proxy.method_call(
            launch::INTERFACE,
            launch::METHOD,
            (vec!["basis", path], "/music"),
        )
    };
    let expect = |path: &str| {
        let (args, cwd) = calls.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(args, ["basis", path]);
        assert_eq!(cwd, "/music");
    };
    send("first.wav").unwrap();
    assert!(calls.try_recv().is_err());
    ready.send(()).unwrap();
    expect("first.wav");
    // The callback stays blocked until all these method calls have replied.
    for n in 0..launch::CAPACITY {
        send(&format!("{n}.wav")).unwrap();
    }
    assert_eq!(
        send("extra.wav").unwrap_err().name(),
        Some("org.freedesktop.DBus.Error.LimitsExceeded")
    );
    assert_eq!(
        send(&"x".repeat(16_385)).unwrap_err().name(),
        Some("org.freedesktop.DBus.Error.InvalidArgs")
    );
    release.send(()).unwrap();
    for n in 0..launch::CAPACITY {
        expect(&format!("{n}.wav"));
    }
    send("última.wav").unwrap();
    expect("última.wav");
    stop.send(()).unwrap();
    dispatch.join().unwrap();
}
