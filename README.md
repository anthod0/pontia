<div align="center">
  <img src="assets/brand/logo-idle.svg" width="64" alt="Pontia">
  <h1>Pontia</h1>
</div>

Pontia gives you a Lead Bot that coordinates coding agents on your own machines from a desktop or mobile browser.

🌐 [Website](https://pontia.dev) · 🖥️ [Dashboard](https://app.pontia.dev) · 🌍 [简体中文](README.zh-CN.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://files.pontia.dev/cloud/hero-window-dark-676bf36f6898.png">
  <img src="https://files.pontia.dev/cloud/hero-window-light-25250a18ba8f.png" alt="The Lead Bot assigns work to 12 helpers, with a preview of the settings page beside the chat">
</picture>

## Bring your own subscription

Pontia runs supported official CLIs and the Claude Agent SDK directly on your machine, reusing your existing subscriptions, API keys, or custom endpoints without extracting or forwarding OAuth tokens.

## Features

- **Hear from the Lead Bot when it needs you.** The Lead Bot brings decisions and approval requests to your Todo.
- **Step into any native session.** Open any helper’s running CLI session to see what it’s doing or take over.
- **Access your local machine.** Securely preview local files, HTML prototypes, and localhost dev servers in a desktop or mobile browser.
- **Use the right model for each role.** Choose a model and one of seven supported CLIs for each role in its Agent Profile.
- **Carry your preferences across sessions.** Bots on the same device recall past decisions and follow the preferences you keep in `USER.md`.
- **Connect securely to every device.** Reach any registered machine from anywhere over a direct, end-to-end encrypted connection from your browser.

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

1. On Linux with systemd user services or macOS 13.5+, install Node.js LTS, npm and the coding CLI you want to use.
2. Run the setup wizard on that machine. Follow the prompts to sign in and register the device.

   ```sh
   npx @pontia/cli init
   ```

3. Open the [Dashboard](https://app.pontia.dev), select your device and give your Lead Bot its first task.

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
