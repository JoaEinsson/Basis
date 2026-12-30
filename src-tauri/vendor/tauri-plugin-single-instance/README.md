# Tauri single-instance adapter

Based on tauri-plugin-single-instance 2.4.3 from crates.io, SHA-256
b3214becf9ef5783c0ae99a3bb25adf5353a7a16ebf53e74b909e29205735c6c.
Upstream licenses and notices accompany the sources. The Linux implementation
uses the same D-Bus name, object path and callback as upstream, via dbus 0.9
instead of zbus 5 (RUSTSEC-2026-0724). Return to upstream when a compatible
release uses a patched dependency. Windows and macOS sources are unchanged.

Linux acknowledges a valid request after adding it to a bounded channel.
The worker waits for Tauri readiness before dispatching callbacks in order.
The receiver can reply while a previous request waits on the disk or window.
The secondary process exits with an error on rejection and never retries a
timed-out call. Run the private bus regression with `dbus-daemon` installed
and `cargo test --manifest-path src-tauri/Cargo.toml --test linux_launch`.
