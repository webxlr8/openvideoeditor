# Tasks: add-ai-generation

## 1. Implementation

- [x] 1.1 Providers tested against local stand-ins (queue, cancel, auth errors).
- [x] 1.2 CLI with background worker and status.
- [x] 1.2a MCP generation tools: built in unify-agent-tool-layer group 6 (`list_models`, `generate_*`,
      `generation_status`, `cancel_generation`, with a person's approval of each quote).
- [x] 1.3 Generate panel with key entry and confirmation.
- [ ] 1.4 Verify against the live provider APIs with real keys (OpenAI request shape unverified against current docs).
- [x] 1.5 Voice cloning, audio clean-up, stock media search. Voice cloning (ElevenLabs, with a consent check) and stock photos and video (Pexels) are in, with the person's own keys (PR #6); verified against local stand-ins, live services pending under 1.4. Audio clean-up is tracked by add-audio-intelligence 4.2–4.4.
