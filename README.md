<div align="center">
  <img src="assets/brand/logo-idle.svg" width="64" alt="Pontia">
  <h1>Pontia</h1>
</div>

Pontia runs persistent Bots on your own machines so you can delegate coding tasks from a desktop or mobile browser. Rather than watching a wall of terminal tabs and worktrees, or mixing parallel work in a single chat, you work with one or more Bots that coordinate background Helpers, isolate task contexts with Topics, and surface decisions in the Messages panel.

🌐 [Website](https://pontia.dev) · ▶️ [Live Demo](https://pontia.dev) · 🖥️ [Dashboard](https://app.pontia.dev) · 📖 [Docs](https://pontia.dev/docs) · 🌍 [简体中文](README.zh-CN.md)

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

- **Claude Code**
- **Codex**
- **OpenCode**
- **Grok Build**
- **Kiro**
- **Google Antigravity**
- **Pi**

See the [Client setup guide](https://pontia.dev/docs/agent-clients) for setup details.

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

Want to explore the interface first? Try the [live demo](https://pontia.dev).

## Screenshots

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>TODO</strong><br>
      Review and reply to questions from your Bot.<br><br>
      <img src="https://files.pontia.dev/cloud/sidebar-todo-1120-ebb71a079b53.webp" alt="Two questions from Juniper in the TODO sidebar">
    </td>
    <td width="50%" valign="top">
      <strong>Context</strong><br>
      Follow the messages behind a decision.<br><br>
      <img src="https://files.pontia.dev/cloud/sidebar-context-1120-ceb96e279035.webp" alt="The original trail question, survey findings and selected naming decision">
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>Preview</strong><br>
      Open a local dev server alongside the chat.<br><br>
      <img src="https://files.pontia.dev/cloud/sidebar-preview-1120-6a627b49a1f9.webp" alt="The local Luma field guide showing the Cedar Spur route">
    </td>
    <td width="50%" valign="top">
      <strong>Workflows</strong><br>
      Track parallel tasks and their dependencies as a workflow runs.<br><br>
      <img src="https://files.pontia.dev/cloud/sidebar-workflow-1120-c73d6cee1fe5.webp" alt="A 14-node Cowork workflow with three tasks complete and three running">
    </td>
  </tr>
</table>

## Documentation

[Installation guide](https://pontia.dev/docs/getting-started) · [CLI reference](https://pontia.dev/docs/cli) · [Security model](https://pontia.dev/docs/security) · [Self-host an Edge](https://pontia.dev/docs/self-hosted-edge)

## License

[Apache License 2.0](LICENSE)

[![As seen on Open Source Alternatives](https://www.opensourcealternatives.to/badge-osa.svg)](https://www.opensourcealternatives.to)
