# Basis audio adapter

Based on Voxio 0.2.3. See the upstream license in this directory.
Local changes support endpoint selection and recovery, ReplayGain handling,
a bounded equalizer, bypass, playback rate, ramps, decoder-side overlap and playback
from a supplied offset before prefill.
Keep the public boundary in the Basis AudioEngine adapter. When updating,
run the DSP and gain tests here and the desktop audio tests in Basis.
