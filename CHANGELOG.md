# Changelog

## [Unreleased]

## [0.12.0] - 2026-12-30

- Make the README the starting point for GPT Image and fix the offline studio (#31)

## [0.11.0] - 2026-12-29

- Run the chat image studio with a broker-owned ChatGPT subscription (#30)

## [0.10.0] - 2026-12-29

- docs: say what opening a drawn picture costs (#29)

## [0.9.0] - 2026-12-29

- Report when image generation may already have spent quota (#28)

## [0.8.0] - 2026-12-28

- Release from main, without a pull request (#26)
- Propagate GPT Image cassette failures to the calling tests (#27)

## [0.7.0] - 2026-12-25

### Changed

- `image --help` says what a call costs, what comes out well and what doesn't. `image generate --help` ends with the prompt for all frames of a GIF in one call, and `image edit --help` shows how to make part of a photo blink or change.

## [0.6.2] - 2026-12-06

- Update the SDK and test harness to Dekopon 0.106.0 and patched Wasmtime.

## [0.6.1] - 2026-11-23

### Fixed

- The chat-image-studio example uses generic /home/you paths instead of a named home directory.

## [0.6.0] - 2026-10-09

### Added

- Owner setting `providerSettings.gpt-image.baseUrl` preserves API path prefixes for generation and editing; the default remains `https://chatgpt.com/backend-api/codex`.
- Synthetic real-component generation and edit fixtures verify streamed request bodies and attached PNG bytes.

### Changed

- Pin the published SDK and testkit to 0.42.0.

## [0.5.0] - 2026-10-04

### Changed

- Pin the published Dekopon SDK and testkit to 0.33.0 and build against HTTP client 1.1.0; keep asset-backed image streaming and the existing authorization boundaries unchanged.

## [0.4.0] - 2026-10-03

### Changed

- Migrate image generation and editing to the streams-only typed provider SDK 0.31.0; piped prompts are read only during authorized invocation, while broker-owned asset and quota boundaries remain unchanged.
- Preserve chat-asset reference schema constraints and CLI rendering guarantees under typed image commands.
- Pin the published core SDK and testkit exactly to crates.io 0.31.0.
