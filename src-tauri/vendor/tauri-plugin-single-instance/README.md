# Tauri single-instance adapter

Based on tauri-plugin-single-instance 2.4.3 from crates.io, SHA-256
b3214becf9ef5783c0ae99a3bb25adf5353a7a16ebf53e74b909e29205735c6c.
Upstream licenses and notices accompany the sources. The Linux implementation
uses the same D-Bus name, object path and callback as upstream, via dbus 0.9
instead of zbus 5 (RUSTSEC-2026-0724). Return to upstream when a compatible
release uses a patched dependency. Windows and macOS sources are unchanged.
