# Dependencies

- FluidAudio (SwiftPM, pinned in native/Package.swift, optional traits disabled) runs the existing NVIDIA Parakeet Core ML export offline.
- AVFoundation and Core Audio capture the microphone and system tap independently.
- Core ML, Accelerate, Foundation, AppKit and libc++ provide native runtime support.
- serde derives typed serialization for speaker labels and transcript segments.
- serde_json encodes JSONL, JSON-RPC and local socket messages.
- sha2 checks SHA-256 digests of all pinned model assets.
- ScreenCaptureKit and CoreMedia provide an audio-only fallback if tap creation fails.
- System curl implements resumable HTTPS transfers for explicit setup only.
- Node runs the synthetic MCP integration test and gathers release notices.
