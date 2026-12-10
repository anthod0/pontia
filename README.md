<div align="center">
  <img src="assets/brand/logo-idle.svg" width="64" alt="Pontia">
  <h1>Pontia</h1>
</div>

Pontia runs persistent Bots on your own machines so you can delegate coding tasks from a desktop or mobile browser. Rather than watching a wall of terminal tabs and worktrees, or mixing parallel work in a single chat, you work with one or more Bots that coordinate background Helpers, isolate task contexts with Topics, and surface decisions in the Messages panel.

🌐 [Website](https://pontia.dev) · 🖥️ [Dashboard](https://app.pontia.dev) · 📖 [Docs](https://pontia.dev/docs) · 🌍 [简体中文](README.zh-CN.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://files.pontia.dev/cloud/hero-window-dark-4751a33b9b34.png">
  <img src="https://files.pontia.dev/cloud/hero-window-light-8788f35a3a21.png" alt="Juniper reports on the field guide release, with two open questions in the Todo panel">
</picture>

## Bring your own subscription

Pontia runs supported official CLIs and the Claude Agent SDK directly on your machine, reusing your existing subscriptions, API keys, or custom endpoints while keeping credentials on your local device.

## Features

- **Multiple Bots and parallel Helpers.** Run one or more persistent Bots on each machine to split ongoing responsibilities, with each Bot delegating independent tasks to background Helpers.
- **Topics for isolated context.** Spin off parallel work into dedicated Topics so each task keeps its own conversation context, files, and Helper updates.
- **Messages panel (Todos and Bookmarks).** Handle decisions asynchronously: Bots turn open questions and approval requests into Todos, and you can Bookmark key replies or results for quick reference.
- **Team collaboration.** Collaborate in shared channels, forum topics, and direct messages. Mention a teammate's Bot with `@` to request work that runs locally on their machine after the device owner reviews and confirms it.
- **Native session takeover and local previews.** Open any Helper's running native CLI session to inspect progress or steer it directly, and preview local files, HTML prototypes, localhost dev servers, and Git changes alongside the chat.
- **Workflows and Schedules.** Run multi-stage Agent Workflows with task dependencies and parallel nodes, or configure recurring Schedules that execute sessions or workflows on your device and report back to a Bot.
- **Agent Profiles and shared memory.** Choose a supported CLI, model, and system prompt for each role in its Agent Profile. Bots on the same device share cross-session memory and follow the preferences kept in `USER.md`.
- **End-to-end encrypted direct device access.** Reach any registered machine from a desktop or mobile browser over a direct, end-to-end encrypted connection via a public or self-hosted Edge.

## Supported clients

| Client | Local sign-in reused | Local history source | Resume | Pontia host OS |
| --- | --- | --- | --- | --- |
| Claude Code | Claude Code account or configured provider | Claude Agent SDK conversation | Continue the same SDK session | Linux or macOS |
| Codex | Account in the service user's Codex home | Codex thread and local rollout log | Resume the thread | Linux or macOS |
| OpenCode v2 | Provider connection in OpenCode | Messages from the local OpenCode service | Reopen the same session in the Dashboard or TUI | Linux or macOS |
| Google Antigravity | Local `agy` Google sign-in | Native history loaded by `agy acp` | Reload the same ACP session | Linux or macOS |

The Pontia host requires Linux with systemd user services or macOS 13.5 or later.

Also supported: Grok Build, Kiro and Pi.

[Client setup](https://pontia.dev/docs/agent-clients) · [Local authentication and privacy](PRIVACY.md)

## Quick start

1. On Linux (with systemd user services) or macOS 13.5+, install Pontia and run the setup wizard to sign in and register your device:

   With Node.js:

   ```sh
   npx @pontia/cli init
   ```

   Or with the shell installer:

   ```sh
   curl -fsSL https://get.pontia.dev/install.sh | sh
   "$HOME/.local/bin/pontia" init
   ```

2. Open the [Dashboard](https://app.pontia.dev), select your device, and create your first Bot.

## Screenshots

### Team channels

Mention a Bot in a shared channel to give it a task and follow its replies.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://files.pontia.dev/cloud/readme-team-dark-6299c6dac162.png">
  <img src="https://files.pontia.dev/cloud/readme-team-light-bb8520a7a097.png" width="100%" alt="Juniper shares revised trail notes in the field guide channel">
</picture>

### Topics and workflows

Follow a task in its own topic and check each workflow stage alongside the conversation.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://files.pontia.dev/cloud/readme-workflow-dark-687186015ec6.png">
  <img src="https://files.pontia.dev/cloud/readme-workflow-light-999d9c01d8c7.png" width="100%" alt="Two offline map tasks run in parallel while the route test waits for both to finish">
</picture>

## Documentation

[Installation guide](https://pontia.dev/docs/getting-started) · [CLI reference](https://pontia.dev/docs/cli) · [Security model](https://pontia.dev/docs/security) · [Self-host an Edge](https://pontia.dev/docs/self-hosted-edge) · [Background sessions and multi-machine recovery](https://pontia.dev/docs/background-sessions-and-multi-machine-recovery)

## License

[Apache License 2.0](LICENSE)

[![As seen on Open Source Alternatives](https://www.opensourcealternatives.to/badge-osa.svg)](https://www.opensourcealternatives.to)

Community: [LINUX DO](https://linux.do)
