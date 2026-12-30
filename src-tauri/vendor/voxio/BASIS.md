# Basis audio adapter

Based on Voxio 0.2.3. See the upstream license in this directory.
Local changes support endpoint selection and recovery, ReplayGain handling,
a bounded equalizer, bypass, playback rate, ramps, decoder-side overlap and playback
from a supplied offset before prefill. Tempo uses WSOLA and sample rate
conversion compensates for filter latency. The playback decoder also exposes
bounded analysis packets, a measured ReplayGain fallback, and PCM WavPack
and APE adapters. WavPack uses the unmodified MPL-2.0 crate
[wavicle 0.2.0](https://crates.io/crates/wavicle/0.2.0).
The output supervisor leaves the process panic hook intact. On Linux it
tolerates transient backend errors during the first 150 ms before the first
buffer. Device-loss notifications still require a new Play request.
Keep the public boundary in the Basis AudioEngine adapter. When updating,
run the DSP and gain tests here and the desktop audio tests in Basis.
