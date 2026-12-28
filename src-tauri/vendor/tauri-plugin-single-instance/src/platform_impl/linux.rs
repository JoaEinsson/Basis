// Basis Linux single-instance transport. Compatible with the Tauri 2 callback.
use crate::SingleInstanceCallback;
use dbus::{
    blocking::{stdintf::org_freedesktop_dbus::RequestNameReply, Connection},
    channel::{MatchingReceiver, Sender},
    message::MatchRule,
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tauri::{
    plugin::{self, TauriPlugin},
    Manager, RunEvent, Runtime,
};

struct Running(Arc<AtomicBool>);
const INTERFACE: &str = "org.SingleInstance.DBus";
const METHOD: &str = "ExecuteCallback";

pub fn init<R: Runtime>(
    mut callback: Box<SingleInstanceCallback<R>>,
    dbus_id: Option<String>,
) -> TauriPlugin<R> {
    plugin::Builder::new("single-instance")
        .setup(move |app, _| {
            let mut name = dbus_id.unwrap_or_else(|| app.config().identifier.clone());
            name.push_str(".SingleInstance");
            #[cfg(feature = "semver")]
            {
                name.push('_');
                name.push_str(
                    crate::semver_compat::semver_compat_string(&app.package_info().version)
                        .as_str(),
                );
            }
            let path = format!("/{}", name.replace('.', "/").replace('-', "_"));
            let Ok(bus) = Connection::new_session() else {
                return Ok(());
            };
            match bus.request_name(name.as_str(), false, false, true)? {
                RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner => {}
                _ => {
                    let proxy =
                        bus.with_proxy(name.as_str(), path.as_str(), Duration::from_secs(3));
                    let args: Vec<String> = std::env::args_os()
                        .map(|s| s.to_string_lossy().into_owned())
                        .collect();
                    let cwd = std::env::current_dir()?.to_string_lossy().into_owned();
                    let (): () = proxy.method_call(INTERFACE, METHOD, (args, cwd))?;
                    app.cleanup_before_exit();
                    std::process::exit(0);
                }
            }
            let handle = app.clone();
            bus.start_receive(
                MatchRule::new_method_call()
                    .with_path(path)
                    .with_interface(INTERFACE)
                    .with_member(METHOD),
                Box::new(move |message, connection| {
                    if let Ok((args, cwd)) = message.read2::<Vec<String>, String>() {
                        if args.len() <= 1024
                            && cwd.len() <= 16384
                            && args.iter().all(|a| a.len() <= 16384)
                        {
                            callback(&handle, args, cwd);
                        }
                    }
                    let _ = connection.send(message.method_return());
                    true
                }),
            );
            let running = Arc::new(AtomicBool::new(true));
            app.manage(Running(running.clone()));
            std::thread::Builder::new()
                .name("basis-instance".into())
                .spawn(move || {
                    while running.load(Ordering::Acquire)
                        && bus.process(Duration::from_secs(1)).is_ok()
                    {}
                })?;
            Ok(())
        })
        .on_event(|app, event| {
            if let RunEvent::Exit = event {
                destroy(app)
            }
        })
        .build()
}

pub fn destroy<R: Runtime, M: Manager<R>>(manager: &M) {
    if let Some(state) = manager.try_state::<Running>() {
        state.0.store(false, Ordering::Release);
    }
}
