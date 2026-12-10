# Local authentication and session privacy

Sign in to the coding client on the computer where Pontia runs, using the same operating-system account as the Pontia service. A session uses that client's existing login or configured provider. Signing in to Pontia authorizes access to your device. The model provider authenticates the coding client separately.

## Signing in from the Dashboard

In **Settings → Agent Clients**, Codex can display a ChatGPT device code. Claude Code and Antigravity can open the provider's sign-in page and accept the returned code. OpenCode offers the methods supplied by the selected provider, including API keys and authorization codes. When you enter a key or code in the Remote Dashboard, the browser sends it over the encrypted connection to your device. The local client completes the provider login and manages the resulting credentials. Pontia Cloud does not proxy the provider's OAuth login.

## Where session data goes

- **Your computer** holds the workspace, native conversation history and Pontia's local session records. The client reads files and runs tools with the permissions of the local process. It sends prompts and relevant context to its configured model endpoint.
- **Your browser** receives the output, command details or file contents you request. Replies and approval decisions travel back to the device over the same end-to-end encrypted connection.
- **Pontia Cloud** manages the Pontia account, device registration and connection authorization. The **Edge** forwards encrypted traffic and can observe routing information, timing and sizes. The browser and device decrypt the session content.
- **Cowork** stores messages and files shared with the team. A result posted to a channel becomes part of the hosted conversation.

See the [security model](https://pontia.dev/docs/security) and the [hosted services privacy policy](https://pontia.dev/privacy).

## Verify in the repository

- Client sign-in flows for [Claude Code](crates/pontia-client-claude/src/auth/login.rs), [Codex](crates/pontia-client-codex/src/auth.rs), [OpenCode](crates/pontia-client-opencode/src/auth.rs) and [Antigravity](crates/pontia-client-acp/src/auth/antigravity.rs).
- [Device connection authorization](apps/cloud/src/routes/api/remote), [encrypted browser/device protocol](crates/pontia-e2e/src) and [hosted data schema](docs/database/cloud.md).
