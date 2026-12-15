# Local ASR feasibility

Apple M2, macOS 27.2.1. The test used four compiled
Core ML bundles and the v3 vocabulary under
`~/Library/Application Support/FluidAudio/Models/parakeet-tdt-0.6b-v3`.

| Candidate | API | Published license |
|---|---|---|
| [Parakeet Ultra](https://huggingface.co/FluidInference/parakeet-ultra-coreml) | FluidAudio AsrManager | CC BY 4.0 |
| [Nemotron 3.5 multilingual](https://huggingface.co/FluidInference/Nemotron-3.5-ASR-Streaming-Multilingual-0.6b-CoreML) | StreamingNemotronMultilingualAsrManager | OpenMDW 1.1 |
| [Parakeet TDT v3](https://huggingface.co/FluidInference/parakeet-tdt-0.6b-v3-coreml) | AsrModels.loadLocal + AsrManager | CC BY 4.0 |
| [Whisper large v3 turbo](https://huggingface.co/ggerganov/whisper.cpp) | whisper.cpp whisper_full | MIT (GGML repository) |

Only v3 is used for the probe. No user-voice benchmark has been performed.

The Rust file probe decoded a 5.84 s synthetic French WAV correctly on this M2.
The first Core ML specialization took 21.59 s, then a fresh process took
0.20 s with the system cache warm. These timings include loading the model.
This is not a measurement of live latency.

In a separate 30-second live test, the system track captured a synthetic French
sentence from a video. The JSONL append completed 611 ms after the detected
end of speech. This single observation includes the silence window and excludes
MCP polling, model reasoning and client rendering.
