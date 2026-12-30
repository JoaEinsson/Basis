// Basis Linux single-instance transport. Compatible with the Tauri 2 callback.
use crate::SingleInstanceCallback;
use dbus::blocking::{stdintf::org_freedesktop_dbus::RequestNameReply, Connection};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};
use tauri::{
    plugin::{self, TauriPlugin},
    Manager, RunEvent, Runtime,
};

struct Running(Arc<AtomicBool>);
#[path = "launch.rs"]
mod launch;

pub fn init<R: Runtime>(
    mut callback: Box<SingleInstanceCallback<R>>,
    dbus_id: Option<String>,
) -> TauriPlugin<R> {
    let (ready, initialized) = mpsc::sync_channel(1);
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
                    let result: Result<(), dbus::Error> =
                        proxy.method_call(launch::INTERFACE, launch::METHOD, (args, cwd));
                    app.cleanup_before_exit();
                    if let Err(error) = result {
                        // The primary may still handle a timed-out call. Never
                        // resend it or start a second player against its state.
                        eprintln!("Could not forward the launch request: {error}");
                        std::process::exit(1);
                    }
                    std::process::exit(0);
                }
            }
            let handle = app.clone();
            launch::listen(&bus, path, initialized, move |args, cwd| {
                callback(&handle, args, cwd);
            })?;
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
        .on_event(move |app, event| match event {
            RunEvent::Ready => {
                let _ = ready.try_send(());
            }
            RunEvent::Exit => destroy(app),
            _ => {}
        })
        .build()
}

pub fn destroy<R: Runtime, M: Manager<R>>(manager: &M) {
    if let Some(state) = manager.try_state::<Running>() {
        state.0.store(false, Ordering::Release);
    }
}
