// Basis Linux single-instance transport. Shared with the private bus regression test.
use dbus::{
    blocking::Connection,
    channel::{MatchingReceiver, Sender},
    message::MatchRule,
};
use std::sync::mpsc;

pub(super) const INTERFACE: &str = "org.SingleInstance.DBus";
pub(super) const METHOD: &str = "ExecuteCallback";
pub(super) const CAPACITY: usize = 8;

pub(super) fn listen(
    bus: &Connection,
    path: String,
    initialized: mpsc::Receiver<()>,
    mut callback: impl FnMut(Vec<String>, String) + Send + 'static,
) -> std::io::Result<()> {
    // Keep filesystem and window work off the D-Bus dispatch thread.
    // Acknowledge only after enqueueing, even during a slow startup.
    let (requests, pending) = mpsc::sync_channel::<(Vec<String>, String)>(CAPACITY);
    std::thread::Builder::new()
        .name("basis-open".into())
        .spawn(move || {
            if initialized.recv().is_ok() {
                for (args, cwd) in pending {
                    callback(args, cwd);
                }
            }
        })?;
    bus.start_receive(
        MatchRule::new_method_call()
            .with_path(path)
            .with_interface(INTERFACE)
            .with_member(METHOD),
        Box::new(move |message, connection| {
            let reply = match message.read2::<Vec<String>, String>() {
                Ok((args, cwd))
                    if args.len() <= 1024
                        && cwd.len() <= 16384
                        && args.iter().all(|a| a.len() <= 16384) =>
                {
                    if requests.try_send((args, cwd)).is_ok() {
                        message.method_return()
                    } else {
                        message.error(
                            &"org.freedesktop.DBus.Error.LimitsExceeded".into(),
                            c"Too many pending launch requests",
                        )
                    }
                }
                _ => message.error(
                    &"org.freedesktop.DBus.Error.InvalidArgs".into(),
                    c"Invalid launch request",
                ),
            };
            let _ = connection.send(reply);
            true
        }),
    );
    Ok(())
}
