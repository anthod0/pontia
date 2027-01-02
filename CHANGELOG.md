# Changelog

All notable changes to Pontia will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.13.1] - 2027-01-02

### Added

- Use `pontia remote --json` to manage remote access without prompts. `pontia remote status` now shows the live tunnel connection.

### Changed

- If you host your own edge, configure wildcard DNS and provide your own wildcard TLS certificate for app previews. You can now use a dedicated subdomain of `pontia.run`.
- Dashboard uses fewer requests to keep Bot and session views up to date. Remote access through Relay also uses fewer network round trips.

## [0.13.0] - 2027-01-02

### Changed

- Remote access now uses a new tunnel protocol. Upgrade your devices to 0.13.0 to connect to the Cloudflare edge. If you host your own edge, upgrade both `pontiad` and `pontia-edge` together.
- App previews now use stable `pontia.run` addresses.
- Bots can run one-off helper tasks in named folders under `$PONTIA_HOME/workspace`. Open files from these tasks in read-only previews in chat.
- Copy, quote, or jump to a message from the Bot context list. On mobile, the session list now slides over Agent chat.

### Fixed

- Fixed Codex disconnects caused by large messages. A failure in one Codex session no longer interrupts live updates in other sessions.

## [0.12.19] - 2026-12-31

### Changed

- `pontia bot update` replaces `pontia bot set-description`. The main Bot can now change its own name, description, client, model, reasoning effort, and avatar.
- Agent Profiles are now called Agent Presets. Use `pontia preset` instead of `pontia profile`, `--preset-id` instead of `--profile-id`, and `--preset` instead of `--profile`.
- Dashboard now explains how Bot and Agent Preset descriptions guide task delegation, how Bot instructions apply across sessions, and how preset system prompts guide helpers.

### Fixed

- Fixed slow upgrades on large message histories by eliminating quadratic work when pairing messages in SQLite migration 0142.

## [0.12.18] - 2026-12-31

### Added

- Authenticate generic webhooks with HTTP Basic authentication or a shared token in a request header.

### Changed

- Bot chats and Topics now group related messages into threads. View a message’s thread in Dashboard or include it as context when creating a Topic.
- `pontia bot send-to-user` now requires `--thread <bmsg_id>` or `--no-thread` in place of `--related-to`. Use `pontia bot thread attach` instead of `pontia bot link-message` to group messages without replying.
- Jump from a recent file to its source message in desktop chat. Quoting a Bot attachment from recent files now preserves the original attachment.
- Find GitHub App actions in the ⋮ menu beside the installation status in Dashboard trigger settings.

### Fixed

- Fixed missing final replies after context compaction when parallel tool calls appeared in a different order in ACP session history.

## [0.12.17] - 2026-12-30

### Added

- Edit writable Workspace text files directly in Dashboard previews. An asterisk marks unsaved changes, and Dashboard warns you if the file has changed on disk.
- Right-click a recent file in desktop chat to locate it, quote it in a message, or copy its name or path.
- Explore how Bots work in parallel on coding tasks with an animated timeline on the Pontia website.

### Changed

- Bots receive helper completion notices in the conversation that started the helper. Interruption requests are now reported separately from confirmed interruptions.
- Manage repository access from the GitHub App actions in Dashboard trigger settings.

### Fixed

- Fixed a delay in delivering queued messages when an interruption request arrived after a turn ended.
- Improved the contrast of message search highlights in light and dark themes.

### Removed

- Removed the local `pontia auto-update` command and update schedule management.

## [0.12.16] - 2026-12-29

### Changed

- New user messages can interrupt a busy Bot or Topic at a safe point. Background messages wait their turn, and Bots process queued messages of the same priority together.
- Search for languages and download speech models in the redesigned Dashboard voice settings.
- GitHub trigger setup suggests organizations from the GitHub CLI and clarifies who owns the GitHub App. Deletion instructions remain visible after you disconnect the app.

## [0.12.15] - 2026-12-28

### Added

- Search chat history across all Bots on this device or filter by Bot with `--bot-id`.
- Open Bot settings from the Dashboard top bar and switch between active and archived topics.

### Changed

- Download speech models in Dashboard settings before dictating. On desktop, use Right Alt to dictate and edit the transcript before sending. On mobile, hold to record, then release to send or slide up to cancel.
- Memory searches automatically refresh highly relevant memories.

### Removed

- Removed `pontia bot memory use`.

## [0.12.14] - 2026-12-28

### Added

- Dictate messages locally in Dashboard on desktop and mobile and manage downloaded speech models.

### Changed

- Search Bot memories and chat history together. Chat history stays read-only.

### Removed

- Removed Cowork and Team collaboration.

## [0.12.13] - 2026-12-26

### Added

- Archive Bots in Dashboard to keep chats and topics read-only and disable their schedules and triggers.
- Enable local semantic search in Dashboard or from the CLI so agents can find memories by meaning.

### Changed

- Manage Bots and topics on dedicated Dashboard pages and edit Bot settings inline.
- View memory connections in the details panel instead of the memory graph.

### Deprecated

- `pontia auto-update` will be removed in a future release. This release removes `pontia auto-update enable`. If you previously enabled automatic updates, you can still run `pontia auto-update disable` to remove the schedule before the command goes away.

## [0.12.12] - 2026-12-25

### Added

- Set up Sentry webhook triggers in Dashboard or from the CLI.
- Swipe to manage to-dos, resolved messages, and bookmarks on mobile.
- Active Topic Bots can create, edit, and delete profiles and refresh the model list for profile validation.

## [0.12.11] - 2026-12-23

### Added

- Preview PDFs, XLSX workbooks, DOCX documents, audio, and video on demand in Dashboard and Cowork.
- Download Markdown tables as CSV files in Dashboard.

### Changed

- Dashboard now shows sessions across devices.
- Dashboard now previews HTML files up to 25 MiB.
- OpenCode no longer automatically imports external root sessions.

### Fixed

- Keep the default Pi model enabled when refreshing the model list.
- Prevent unrelated Pi sessions from registering with Pontia.

## [0.12.10] - 2026-12-23

### Added

- Refresh the current agent client’s model list from Dashboard model pickers.
- Preview more local images and images embedded in Markdown. HTML previews now load assets from relative paths.

### Changed

- The Dashboard Files tab is now called Artifacts.
- Pi sessions now run in the background without tmux.
- Pontia now uses its own Codex app server and leaves Codex’s default startup services alone.

### Fixed

- Dashboard image previews stay visible when a Bot switches sessions.

## [0.12.9] - 2026-12-21

### Added

- See live trigger events in a Bot’s main conversation and in topics.
- Create an Agent Preset directly from an optional suggestion in Bot chats.

### Changed

- Dashboard settings now call Agent Profiles “Agent Presets”. Bot handoffs list built-in agents first.
- Custom MCP connections now explain the OAuth sign-in options more clearly.

### Fixed

- Ordinary Bot helpers now consistently start in YOLO mode.
- Dashboard chats now render standalone mentions formatted as inline code correctly.

## [0.12.8] - 2026-12-20

### Added

- Trigger a Bot when a local file or a direct entry in a watched directory changes.
- Receive Shopify Classic HTTPS webhooks as triggers.
- Ask a Bot to draft a custom MCP connection and review it in the chat.
- Follow public RSS, Atom and JSON feeds with optional keyword filters and one notification per check.
- Connect Spaceship from the built-in MCP catalog by pasting the callback URL after sign-in.

### Changed

- Custom remote MCP sign-in now defaults to pasting the callback URL after authorization.
- MCP connections require explicit approval once setup is complete. Bots cannot overwrite servers that already have credentials.
- `pontia up` waits up to 60 seconds for startup, up from 15 seconds.

### Fixed

- Bot Session rotation counts only time spent idle between tasks.
- Desktop replies to Todos and Bookmarks now use the same outgoing message queue as regular Bot messages.

## [0.12.7] - 2026-12-19

### Added

- On mobile, swipe left on the Bot list to return to the previous chat.

### Changed

- Bot handoffs carry over less chat history and clarify which instructions apply to the next Session.

### Fixed

- Dashboard and Cowork reconnect when the PWA returns to the foreground.
- Edge now uses HTTP/2 keepalive to detect and close unresponsive browser connections.
- MCP OAuth connections stay connected when access tokens expire and can be refreshed.
- MCP OAuth resource matching now respects URL origins and path segment boundaries.
- OpenCode now paces log replay so the client can keep up.

## [0.12.6] - 2026-12-18

### Added

- Open cached Bot chats while your device is offline or reconnecting. The Dashboard keeps the Bot list visible and lets you retry if loading fails.
- Start a trigger draft from Automation in the current Bot or Topic chat. You can create disabled Linear, Paddle Billing, and generic webhook triggers and add signing secrets later.
- Bots and Sessions can list reusable trigger secret names and import secrets from files when creating or updating triggers.
- New guides cover trigger setup and custom MCP servers. The CLI help now explains trigger sources and event delivery.

### Changed

- Secrets entered in chat are attached as temporary files by default. Choose vault storage to save them for reuse.
- On mobile, the Bot list slides over the chat and slides back out when dismissed.
- The Dashboard keeps pasted MCP configuration visible and confirms successful imports inline.

### Fixed

- Schedules and triggers stay in place in the Dashboard sidebar when you enable or disable them.
- You can delete unused trigger secrets. The secret selector is disabled when there are no secrets to choose from.
- Fixed OAuth discovery for Aliyun MCP servers using the OpenAPI gateway.

### Removed

- Removed the Buffer preset from the MCP catalog.

## [0.12.5] - 2026-12-17

### Added

- Connect an MCP app or set up a trigger from a Bot chat. Pontia sends a confirmation to the conversation where you started.
- Receive matching posts from X Filtered Stream and signed webhook events from Stripe, Paddle Billing, and Linear. The Dashboard guides you through setup for each provider.
- Paste an MCP server configuration into the Dashboard or search the expanded Quick connect catalog. New apps include GitHub, Gmail, Google Drive, Calendar, Docs, Slack, Canva, Vercel, Feishu, and Amap.
- You can follow links, submit forms, and download files from isolated HTML previews.

### Changed

- The Bot Automation panel brings schedules, triggers, and workflows together. Device navigation now includes Apps and an Automation menu.
- New webhook URLs stay the same when your device changes its Edge connection. Upgrading disables unsigned and bearer-token webhook triggers. Configure a signing secret before re-enabling them.
- MCP settings show configured servers first and prioritize apps for your locale. More apps offer guided sign-in or API key setup.
- The documentation now covers MCP and triggers in four languages.

### Fixed

- Expanded Todo and Bookmark messages scroll with the panel and stay above the reply bar. Opening another message collapses the previous one.
- Slow MCP token refreshes no longer block Session startup indefinitely. You can reopen the history of an exited ACP Session without connecting to MCP servers.
- Replayed X events no longer generate duplicate messages for the same trigger.

### Removed

- Removed the WordPress preset from the MCP catalog.

## [0.12.4] - 2026-12-17

### Added

- Connect Cloudflare and Notion from Quick connect in MCP settings. The page also explains that credentials and tokens stay on your device.
- The local Dashboard lets you choose an existing webhook secret or generate one in your browser. You can reveal and copy the selected secret on demand.
- Reply directly from Todo and Bookmark cards. Attached images open from thumbnails in the image viewer, and other files appear by name.
- `pontia bot helper reply` reads from standard input when you omit `--message`.

### Changed

- GitHub trigger setup now guides you through creating and installing a GitHub App. You can search authorized repositories, events, and actions, remove selections as tags, and refresh GitHub data on demand.
- Trigger forms and event details now open with their sections expanded. You can search trigger types and see when the type is locked after creation.
- Todo cards make it easier to locate the original message or mark it complete. Every Bookmark card now has a remove button.
- Cowork requests appear as plain text in chat. Pontia marks external request and trigger content separately from instructions, even when the content contains lookalike markers.
- Bot typing indicators respect reduced motion preferences.

### Fixed

- Grok ACP retries startup and model discovery when expired credentials leave models missing.
- MCP settings refresh after you finish signing in from another tab. If sign-in fails, you can copy the callback URL from the error page.

## [0.12.3] - 2026-12-16

### Added

- You can create webhook triggers in the Dashboard and manage their URLs and authentication settings.
- Connect a GitHub App to send events to a Bot chat or Topic. You can filter events by repository, event type, and action.
- `pontia client list` shows which Agent Clients are installed. You can enable registered ACP clients with `pontia setup` without starting the daemon.
- Getting Started now includes a prompt you can copy to ask an Agent to install Pontia.

### Changed

- When creating or editing a trigger in the Dashboard, you now choose a Bot chat or Topic as the destination. Session destinations are no longer available in that form.
- On mobile, the chat list groups Bots by device.
- You can complete Todos from the list and collapse expanded Todos and bookmarks from the message header.
- MCP sign-in opens in a new tab.

### Fixed

- Pontia now tries to recover disconnected ACP sessions before handing off a Bot conversation. Brief retries no longer show a notice in chat.
- The Dashboard now waits until you expand a tool call to render its details, reducing the time spent displaying long chats.

## [0.12.2] - 2026-12-16

### Added

- In the Dashboard, you can monitor device load, set system load triggers, and review past events. Choose a Bot chat or session to receive each trigger's messages.

### Fixed

- On mobile, tab lists stay below the Dashboard header as you scroll.
- The Dashboard reuses encrypted sessions when you switch pages and retries stalled live updates.

## [0.12.1] - 2026-12-15

### Added

- You can sign in to external MCP servers with OAuth from the local or public Dashboard. Pontia refreshes tokens as needed when you start a session.
- You can choose which individual ACP Agents can use each MCP server.

### Changed

- On mobile, swiping back from a Bot chat reveals the live chat list as you drag. The new chat sheet gives the Agent Client and model controls more space.
- Schedule rows now point to the details page. To run a schedule from the list, use the row's actions menu.
- Memory retrieval and Dreaming now use a dedicated Memory mode with file reading and shell commands.

## [0.12.0] - 2026-12-15

### Added

- In Dashboard settings, you can connect external MCP servers, store their secrets on your device, and choose which Workspaces and Agent Clients can use them. Changes apply to new sessions.
- You can mention Bots and Topics in Dashboard chats. Mentions appear as inline chips as you type, and Topic mentions show their Bot.
- You can switch Agent Profiles for scheduled sessions and individual workflow stages.
- Dashboard file previews let you inspect local links and browse session directories.
- You can quote the image you're viewing when replying to a Bot.

### Changed

- Team is off by default on each device. To use Team, turn it on in Common settings on at least one device.
- On desktop, Dashboard groups Workspaces and lets you browse their root directories inline.
- On mobile, swipe left on a Bot message to reply. Swipe left on a session to pin it or right to archive it. Git actions now require a tap after swiping.

### Fixed

- Quoted images now stay within their thumbnail bounds.

## [0.11.27] - 2026-12-14

### Added

- In Dashboard, you can choose YOLO mode for new sessions with supported Agent Clients. Dashboard remembers your choice for each device and Workspace.
- On desktop and mobile, open a schedule in its own Dashboard page to edit session or workflow prompts and navigate between workflow stages.

### Changed

- Pontia now waits up to 45 seconds for the runtime to start, up from 30 seconds.
- Grok's Bash approval prompt now makes clear that it remembers the selected command for the current project.

### Fixed

- When you return to a Codex session, Dashboard restores cached history without briefly showing only the current prompt.
- Dashboard limits syntax highlighting for large tool outputs to keep the chat responsive.

### Security

- Updated Vite and Rolldown to address CVE-2026-140097.

## [0.11.26] - 2026-12-14

### Changed

- Bots can now exchange up to 10 messages per thread, up from 6.
- Bots track unrelated requests separately and send a separate reply for each.
- Dashboard now places status actions for marked messages on the right.

### Fixed

- Dashboard now keeps offline pages and their cached assets on the same version and reports missing build files correctly after updates.

## [0.11.25] - 2026-12-14

### Added

- When a Bot message fails to send, Dashboard shows the reason below the message and offers actions such as retrying, signing in, or switching models.
- Dashboard shows live progress while you set up an Agent Client.

### Changed

- `pontia uninstall` now removes Pontia-managed Pi and Codex installations. It keeps other Agent Client installations, configuration, credentials, and history.
- Dashboard keeps Agent Client sign-in and installation status in sync between onboarding and settings.
- Dashboard distinguishes quota requests that time out from those that hit a rate limit.

### Fixed

- Replying to a todo from the Todo list or quoting it in Bot chat now leaves it open until you mark it done.
- Bot refresh errors no longer appear in the mobile message composer.
- Dashboard now recognizes Agent Clients that use a local browser callback for sign-in.
- Pi saves your provider, model, and thinking level. OpenCode applies model changes while running, and editing model settings preserves symbolic links.
- In the Cloud homepage demo, Enter sends a message only from the composer, and sidebar counts reflect the current conversation.

## [0.11.24] - 2026-12-13

### Added

- Pontia checks for Antigravity and Kiro updates against their official release lists.
- Open Dashboard directly from Cloud account settings.

### Changed

- Device settings now show masked secret previews in batches. Select Load more to see additional entries.
- Pontia skips automatic checks for disabled agent clients.

### Fixed

- Dashboard gives connections time to recover before showing a warning when you return to the app.
- Long task names now fit within the mobile Topic panel.

### Security

- Dashboard masks detected secrets in input history and prompts you to review them in inline Bot replies.
- Topic Bots have read-only access to shared Profiles and can link messages only within their own Topic.
- Session file access now blocks sensitive credential files and incomplete uploads.
- File previews block form submissions, and preview servers reject cross-site writes. Mermaid diagrams can no longer load external stylesheets.

## [0.11.23] - 2026-12-12

### Changed

- On mobile, tap the active Topic chip to return to the Bot chat. Bots without Topics now hide the Topic buttons.
- Updated the Cloud blog post on working with parallel coding agents in all four languages.

### Fixed

- Dashboard opens local file previews from Markdown links that use `file://` URLs.
- Antigravity quota windows remain visible when the client omits the reset time.
- The embedded Dashboard demo stays below the sticky header on the Cloud homepage.

## [0.11.22] - 2026-12-12

### Added

- Choose the default model and reasoning effort for built-in agent clients in Dashboard settings.
- Preview and download sent uploads from Session file cards. Dashboard Markdown displays workspace images inline and asks before loading external images.
- Active Topic Bots can manage shared Profiles, link messages within their Topic, and rename, pin, unpin, or archive that Topic.

### Changed

- Open pinned Topics from the mobile Bot directory or above the chat composer. Message actions are easier to reach on touchscreens.
- Device settings reflect files in the private secrets directory. You can reveal and copy values in place, and local chat prompts you to review detected secrets when you paste text.

### Fixed

- Bot message exchanges appear only in the conversations that took part.
- Reasoning effort indicators show the correct strength regardless of the order in which a client lists its options.
- Long Topic text, secret names, and multiline secret values stay within their panels and dialogs.

## [0.11.21] - 2026-12-12

### Added

- Save named secrets on a device and reference them in chat. Device settings let you reveal, copy, rotate, or delete individual secrets.
- Review a detected secret before sending a Dashboard chat message. Cowork blocks detected secrets in messages and Topics.
- Browse draft and sent images in a gallery.

### Changed

- Edit Bot instructions in a dedicated tab. Pinned Topics stay visible when their Bot is collapsed, and the sidebar no longer needs a separate control for pinning the whole Topic tree.
- The Cloud homepage demo highlights messages opened in context, keeps the chat visible, and offers message actions in a dropdown menu.
- The client usage refresh button animates while quota details load.

## [0.11.20] - 2026-12-11

### Added

- A main Bot can create another Bot on the same device. Bots and Topics can discover and message one another across the device.
- Transfer a running helper to another Bot or Topic and continue the same Session there.
- Edit a Bot’s `AGENTS.md` instructions directly in the Dashboard.

### Changed

- Expand and pin a Bot’s Topic tree in the Dashboard sidebar. In the main conversation, expanded Topic exchanges can also be collapsed from the last message.
- Session messages show their source in a badge above the message. The Messages panel groups actions for todos and bookmarks in one row, and the Cloud homepage demo follows the same layout.

### Fixed

- Pending Bot messages keep their place when saved, and canceled Dashboard requests no longer trigger error notifications.

## [0.11.19] - 2026-12-11

### Added

- The main Bot can use the CLI to create, rename, pin, and archive Topics.
- Antigravity users can sign out directly from Pontia.

### Changed

- Starting a new Bot conversation requires guarded mode. Each Bot has its own `AGENTS.md`, and Bot and Topic Sessions receive the current user preferences at handoff.
- In Bot chats and Topics, the Dashboard displays messages as soon as you send them. It groups consecutive failures and hides their notices after recovery.

### Fixed

- Each Bot chat and Topic shows its own todos and sidebar indicators. After you send a message, the Dashboard waits longer for a reply before showing a no-reply notice.
- Pi Session history preserves the full timeline. Device login codes remain available until the login session ends.

## [0.11.18] - 2026-12-11

### Added

- The Dashboard shows failure details for Codex, Claude Code, Pi, OpenCode, and ACP Sessions. Depending on the failure, you can retry, sign in, or change the model.
- In Bot chats and Topics, you can see which message failed. Workflows and scheduled runs also report the underlying Agent failure.

### Changed

- Public Cloud pages report anonymized errors. The privacy notice describes what is collected.

### Fixed

- On macOS, Pontia.app uses a correctly scaled icon, and service reloads wait for launchd to remove the previous service.
- Codex setup waits for its control socket to become ready. Passing an unknown argument to `pontiad` now produces an error before the daemon starts.

## [0.11.17] - 2026-12-10

### Added

- In Messages, review todos and bookmarks across Bots. On multi-device Dashboards, the desktop sidebar can show all devices together.
- Move a schedule to another Bot chat or Topic. Future runs use the new destination, and earlier runs remain in its history.
- Open the Dashboard from Pontia.app in the macOS Applications folder. The installer includes completion instructions in English, Japanese, and Simplified Chinese.

### Changed

- The Dashboard opens to Bots. Start a new Session at `/chat`. Bot, Topic, and Team views show a preview of their layout while loading.
- Try guided conversations in the Cloud homepage demo. The guides now cover mobile approvals, background Sessions, and recovery across machines.
- The Cloud blog has a new article in English, Japanese, Brazilian Portuguese, and Simplified Chinese about managing multiple Claude Code Sessions.
- Cloud’s privacy notice explains how public pages measure reading engagement and which pages lead visitors to sign in.

### Fixed

- Topics created with only a title open while their Session wakes up. Topic suggestions appear when a draft starts with `#`, and short Topic drafts stay on one line.
- Mobile panels and actions stay within the viewport. On desktop, Topic messages scroll beneath the top bar.

## [0.11.16] - 2026-12-10

### Changed

- Expand a tool call in a Dashboard Session to inspect command output, read code with line numbers, or open a web search result. File edits show which lines the client replaced.
- Bot message menus use distinct icons for marking a message as a todo and marking it done. Hovering over a quote highlights the arrow back to the original message.
- The Cloud homepage demo includes more Bots and Sessions. Its Workflow list scrolls within the sidebar, and its Context and Workflow icons match the Dashboard.
- The macOS installer displays a Pontia-branded background.
- Device tunnel logs show why a connection ended and how long the device will wait before reconnecting.

## [0.11.15] - 2026-12-09

### Added

- Install Pontia on Apple silicon or Intel Macs with a single macOS installer, then sign in through your browser.
- Send scheduled results to a Bot Topic and follow the Topic Bot’s Workflows in its conversation.
- Bookmark Bot messages and find them alongside todos in the Dashboard’s Messages panel.
- Use the chat composer’s `#` menu to switch Topics or create a Topic from the main Bot conversation.

### Changed

- New Bots and empty Topics open with a greeting. Exchanges between the main Bot and a Topic Bot appear in both conversations, and the main Bot can see progress summaries for active Topics.
- The composer shows the current Topic. Quoted messages use the same caption layout while composing and after sending.
- The Cloud homepage demo shows independent Topics and Workflow activity. The Cloud blog adds “T3 Code vs OpenClaw” and “After the Software Factory” in four languages.

### Fixed

- Topic submenus stay within their column, the sidebar waits for Topics to load before expanding, and activity dots reflect busy Sessions.
- Zoomed Mermaid diagrams stay visible as you pan.

## [0.11.14] - 2026-12-09

### Added

- The collapsed desktop sidebar shows active Sessions grouped by workspace. Bot avatars indicate when a Topic is working.
- When `pontiad` and its Edge run on the same server, the tunnel prefers a local connection verified against the Edge’s TLS certificate. The getting-started guide links to setup instructions for this deployment.

### Changed

- Switch Topics from the Bot chat header on desktop and mobile. The detached Topics column lists open Topics across Bots, with pinned Topics first and the rest ordered by recent activity.
- The Cloud blog has updated Japanese, Brazilian Portuguese, and Simplified Chinese posts. Each post now includes a localized link to a related Pontia feature or guide.

### Fixed

- In a Topic chat, you can reload the Topic’s Session and retry an unanswered message. Bot chat also avoids duplicate refresh errors.
- Creating a Topic closes the dialog before opening the conversation. Empty Topic lists stay collapsed in the sidebar.

## [0.11.13] - 2026-12-09

### Changed

- Create a Bot or Topic from the desktop sidebar’s Bots menu, or start a Topic directly from the detached Topics column. Click the active Bot in the sidebar to expand or collapse its Topics.
- The All topics view has tabs for active Topics, Topics with open todos, and archived Topics. Pin, rename, copy a link, or archive a Topic from its actions menu on desktop and mobile.
- Keyboard shortcuts now appear last in Dashboard settings.

## [0.11.12] - 2026-12-08

### Added

- Create a Bot Topic directly in the Dashboard, with an optional first message. When you start a Topic from an existing message, the Topic Bot greets you with context from the main conversation.
- Open Topics from the desktop sidebar or the mobile Bot chat header. On wide desktop screens, keep the Topic list in a separate column while you chat.
- The main Bot receives a notice when a Topic is created, archived, or reopened. Its handoff shows a message preview for each active Topic, giving priority to the latest Bot reply.

### Changed

- Topic conversations show imported context as full messages and use the same work status indicators as the main conversation. Topic properties are available from the actions menu.
- Long Topic conversations load more smoothly as you scroll. Sending a message scrolls to it, and a button lets you jump back to the latest message.

### Fixed

- Switching Dashboard devices restores the target device’s query parameters. On mobile, Bot conversations scroll beneath the chat header again.

## [0.11.11] - 2026-12-08

### Added

- Organize Bot conversations into Topics in the Dashboard. Each Topic has its own Session, replies, and activity indicator. Rename, pin, close, or reopen a Topic, and retry an unanswered message from its conversation.
- Resume a blocked Workflow in place. Answer its blocked nodes, or edit the affected steps and resume with completed work preserved.
- View Grok Build subscription usage in Dashboard settings.
- Pass multiline messages to `pontia bot helper create` and `pontia bot helper send` through standard input.

### Changed

- A schedule with one step now runs a Session using that step’s Profile and instructions. Schedules with multiple steps run Workflows.
- Cowork keeps the Team workspace open when navigating between channels, forum topics, and settings.
- Dashboard chat preserves line breaks in user messages. Switching devices preserves the current URL query and fragment.
- The public changelog now shows 30 releases per page.

## [0.11.10] - 2026-12-08

### Added

- Dashboard side panel selections are reflected in the URL, and the mobile Dashboard now shows plan entries in Session chat.
- Browse the public changelog five releases per page.

### Changed

- Session chat displays tool calls and results more consistently across Pi, Claude Code, Codex, OpenCode, and ACP clients. Built-in web searches appear as expandable tool calls.
- Claude Code sign-in and sign-out use the native Claude CLI.
- Local commands authenticate with credentials scoped to their Session. Bot peer commands use the Bot’s tool credentials.
- Session titles and tmux names no longer use Session roles.
- Simplified Chinese blog posts have revised titles, descriptions, and metadata.

### Fixed

- Upgrading an Agent Client preserves the existing `pontiad` service configuration.

## [0.11.9] - 2026-12-07

### Added

- Bots on the same device can use `pontia bot peer list` and `pontia bot peer send` to find one another, send messages, and reply in a thread. Expand an exchange in Dashboard chat to read both sides.
- Drag Bots in the Dashboard sidebar to save a separate order for each device.
- Dashboard settings show Kiro credit usage when available.

### Changed

- Cowork forum lists preview each topic’s opening message. Topic actions are available in desktop and mobile headers, and channel updates trigger fewer repeat refreshes.
- ACP shell commands appear as expandable Bash steps in live Sessions and history. Session step icons now appear without a background.
- The Dashboard star prompt links to the Pontia Dev Team. Schedule filters no longer show counts.
- Browse the blog by page or month. English posts have revised titles and descriptions, and 18 posts have new Simplified Chinese editions.

### Removed

- The Agent Profile presets no longer include Copywriter or Motion designer.

### Fixed

- Reloading a busy Bot interrupts its active Session so the reload can proceed.
- When run as a systemd or launchd service, `pontiad` picks up tools and environment settings from the user’s login shell. After a Pontia update, client maintenance runs with the newly installed CLI.
- Dashboard chat keeps message text visible when Markdown rendering fails. Checkboxes and radio buttons show their selection, the client Upgrade button appears only when an update is available, and the Chinese changelog link opens the correct page.

## [0.11.8] - 2026-12-07

### Added

- Check for Agent Client updates in Dashboard settings or with `pontia client upgrade --check`. Upgrade Codex, OpenCode, Pi, Antigravity, Kiro, and Grok from the Dashboard or with `pontia client upgrade <client>` using the detected installation method.
- Schedule a Workflow with `pontia schedule create`. The Dashboard shows its overlap policy and lets you open individual Workflows from the schedule history.
- Self-hosted Edge deployments can use an existing TLS certificate for the control domain and configure wildcard previews during setup. The deployment page lists the DNS record and certificate required for the preview domain.
- Cowork topic creators and team owners can close and reopen forum topics. Empty Team workspaces now show an invitation to the Pontia Dev Team.
- Read release notes at `/changelog` or follow the changelog link in the Dashboard update notice.

### Changed

- Edge control hosts use HTTP-01 for ACME issuance and renewal. Allow inbound TCP port 80 for validation. Managed preview wildcard certificates continue to use DNS-01.
- The Getting Started guide groups installation commands into tabs by installation method.
- Team and Cowork screens use plainer English. Dashboard messages clarify how agents should handle temporary secret files.

### Removed

- The `pontia bot profile` alias was removed. Use `pontia profile` to manage Agent Profiles.

### Fixed

- The Dashboard reconnects when the installed web app resumes with a stalled connection.
- The Dashboard refreshes Agent Client account and quota details when you open settings. Old installation results expire, and a detected client no longer shows an earlier install failure.
- Mobile settings show a single About Pontia entry, and the desktop update notice fits its localized text.

## [0.11.7] - 2026-12-06

### Added

- Cowork supports forum channels and topics linked to chat messages on desktop and mobile.
- The Dashboard shows subscription usage for the selected Agent Client when usage data is available.
- The Dashboard memory graph lets you choose how far back to look, from 24 hours to the full history.

### Changed

- Cowork team invites use short, copyable codes. Create a new invite to replace a link issued before this release.
- The memory graph shows the label for the active topic only.

## [0.11.6] - 2026-12-06

### Added

- Send follow-up instructions to an active Workflow node with `pontia workflow send`.
- Bots can read the channel context for a delivered Cowork request. The request appears in Bot chat.

### Changed

- Dashboard chat renders Markdown in user messages, and the memory graph shows labels when you focus on a node.
- Expanded Dashboard commands show execution status and let you copy the command and its output separately.
- Bot prompts and handoffs shorten long whole-message quotes. Bots can retrieve the full message from chat history.

### Fixed

- Workflow nodes resume after an asynchronous turn interruption.
- The first Session prompt stays visible while native history loads.

## [0.11.5] - 2026-12-05

### Added

- Explore memory connections over time in the Dashboard and jump to a selected memory on the timeline.
- Edge operators can use a custom domain and supply their own TLS certificate for previews.

### Changed

- Manage shared Agent Profiles from the local CLI with `pontia profile`.

### Fixed

- Cowork retries interrupted deliveries and recovers team connections after a disconnect.

## [0.11.4] - 2026-12-05

### Added

- Choose Online or Invisible separately for each Cowork team from your row in the member list.
- Five Cowork guides are now available in Japanese and Brazilian Portuguese.

### Changed

- Team owners can manage members, invites, and channels from the desktop or mobile workspace. Members have a settings view for their own Bots and team membership.
- The Cowork member list shows you first and hides presence dots for other offline users.
- Cowork updates Bot availability from the device connection and respects the device's Team settings when reporting Bot activity or replying to requests.

### Fixed

- Channels hide request rows after a Bot returns a reply. Cowork requests no longer display local Bot reply counts.

## [0.11.3] - 2026-12-04

### Added

- Cowork channels and direct messages support file attachments with local previews, upload progress, and retries. Confirmed requests can deliver attachments to the Bot's device, and Bots can return files with `pontia cowork reply --file` when permitted.
- Cowork members can open direct messages from the member list. Team owners can edit the team name, description, and avatar in settings.
- Memory settings include an interactive graph for exploring relationships and editing memory entries.

### Changed

- Cowork shows pending messages and mentions in separate tabs with counts. Bot activity and request reply counts update from the Dashboard.
- The five English and Simplified Chinese Cowork guides now cover shared workspaces, Bot inboxes, and local agent collaboration in more detail.

### Fixed

- Pending Session timelines stay visible during retries, and ACP Session history recovers when an active prompt reattaches.
- Archiving a Cowork channel clears its mentions. Deleting unread direct messages updates the unread count and conversation preview.
- Team presence updates work in the public Dashboard, and the cursor appears in the correct position in an empty Cowork composer.

## [0.11.2] - 2026-12-04

### Changed

- The Cowork blog posts clarify how teammates review local agent requests and hand off work for release.
- Releases now wait for Cloudflare deployments to succeed before publishing.

### Fixed

- The Dashboard refreshes the route to a remote device when its cached Edge is unreachable or its tunnel fails.
- Pontia Cloud can resolve Edge addresses, update Cloudflare DNS records, and send Edge update notifications from Cloudflare Workers.

## [0.11.1] - 2026-12-04

### Added

- Five blog posts in English and Chinese cover shared AI workspaces, local agent inboxes, mentioning teammates' coding agents, private logs and channel replies, and how Cowork compares with Claude Code agent teams.

## [0.11.0] - 2026-12-04

### Added

- Cowork teams can use channels and direct messages on desktop and mobile. Team members can review incoming requests and choose which ones to send to their Bots.
- The Dashboard supports Antigravity sign-in and recalls recent composer input with the arrow keys.

### Changed

- File previews show the file path, and the Dashboard remembers recently opened previews.
- Shutdown, Bot tool commands, and Workflow and Schedule commands now use the loopback-only local API.

### Fixed

- ACP Sessions recover after a daemon restart, and OpenCode setup finds native installations outside the shell search path.
- Codex Session history includes custom tool calls, and an active turn retains its state when the Session becomes ready.

## [0.10.5] - 2026-12-02

### Added

- OpenCode is available as a built-in Agent Client with installation, authentication, Sessions, controls, interactions, history, and forks.
- The homepage Dashboard demo can open fullscreen.

### Changed

- **Breaking:** `pontia bot send-to-user` now reads replies only from standard input; the `--message` and `--message-stdin` options have been removed.
- Blog posts use clearer calls to action.
- OpenCode setup and usage are documented across the website and CLI reference.

### Fixed

- OpenCode daemon recovery persists across Pontia restarts.
- Large Markdown previews remain responsive, and file-link icons stay attached to inline links.
- Dashboard queries are restored separately for each device.
- CLI help links end with a newline.
- Public localized pages retain their cache headers.
- Website previews work on Pontia development hosts, and analytics requests pass the content security policy.

## [0.10.4] - 2026-12-01

### Added

- Bot conversations show related Workflow activity inline with links to Workflow details.
- `pontia bot send-to-user` can read complete replies from standard input.
- Workflow references appear as chips while composing Bot and Session messages.
- A new guide compares local coding-agent task DAGs with agent loops.

### Changed

- Kiro sign-in remembers the IAM start URL for later logins.
- `pontia login` enables remote access after authentication.
- Empty remote Dashboards guide CLI login separately from first-device setup.
- Workflow documentation covers DAG scheduling and controls, and the CLI reference lists every Workflow command.
- The homepage gives installation a more prominent path.
- Chinese product touchpoints use the Qiao name.
- Settings omit redundant helper copy.

### Fixed

- Device authorization allows 15 minutes to complete login.
- Hovering a Workflow row no longer hides the first row.

## [0.10.3] - 2026-12-01

### Added

- Quote Workflow references from Bot and Session views into chat.
- Active Workflows appear in related Bot and Session views with direct links to their details.

### Changed

- Bot helpers require an explicit Agent Profile, and built-in profiles can run with full permissions.

### Fixed

- Bot handoffs preserve helper notifications across compaction and keep identity context within budget.
- Closing a helper no longer ends its parent Bot Session.
- Workflows continue after invalid Agent Client history entries and remain visible in Bot status updates.
- Image previews refresh when the underlying file changes.

## [0.10.2] - 2026-12-01

### Added

- Open Workflow details from mobile Bot and Session menus.
- Bot generation handoffs include helper instructions, recent helper replies, and unfinished Workflow progress.

### Changed

- Workflow details emphasize node dependencies, Session state, and direct pause, resume, cancel, and answer actions.
- Built-in Agent Profiles appear consistently in Bot, schedule, and Workflow views.

### Fixed

- Bot chats show accepted messages immediately and no longer report no reply after a reply arrives.
- Dashboard connection notices report retry progress and recover cleanly after reconnecting.

### Removed

- Removed legacy custom ACP client records and the `--id` selector from `pontia client` commands. Agent Clients are selected by their built-in short IDs.

## [0.10.1] - 2026-11-30

### Added

- View live Workflow progress in the Dashboard sidebar, open linked Sessions, and cancel or edit a Workflow.
- Choose the Dashboard font size and manage Agent Client authentication from settings.

### Changed

- Workflows can run independent branches in parallel and show their definition and current state in the Dashboard.
- Mobile device settings combine Pontia versions, update controls, and feedback links in one About section.

### Fixed

- Bot chats retry unanswered messages and keep the side panel open when switching Sessions.
- Timeline history handles invalid ranges without affecting other history requests.

## [0.10.0] - 2026-11-30

### Added

- Schedule recurring Sessions with cron, trigger a run on demand, and inspect run history from the Dashboard or `pontia schedule`.
- Copy a file path from its Dashboard file card. Git history now shows commit refs alongside each commit.

### Changed

- The Workflow Dashboard has been removed. Use `pontia workflow run --steps` to supply a JSON definition inline or pass `--steps -` to read it from standard input.
- Session interactions appear above the chat composer and close after submission. Claude interactions accept custom text answers.

### Fixed

- Bot handoffs retain the latest helper reply and preserve older records when an entry is oversized.
- The Dashboard can recover device update status after the event stream disconnects.

## [0.9.11] - 2026-11-29

### Added

- When a Bot finishes a turn without replying, choose Reload to start a new Session with your next message.

### Changed

- The Public Dashboard keeps the current Session open while a device reconnects. Connection notifications show when the device is back online and offer a retry when the connection fails.
- Mobile Dashboard settings use the same language selector as desktop. Composer actions open in the standard mobile sheet.
- File mentions, slash commands, and Agent Client settings use the standard Dashboard overlays.

### Fixed

- On mobile, going back from a Bot chat returns to the Bot list.
- The Git panel reopens faster.
- Appearance controls fit their labels, and loading icons line up with notification text.

## [0.9.10] - 2026-11-29

### Added

- Check a device's `pontiad` version in the Public Dashboard, start an update, and track its result when the device reconnects.
- Choose a custom HTTPS port when deploying a self-hosted Edge from Cloud. Enrollment checks the selected port before proceeding.
- View Mermaid diagrams in Dashboard Markdown. On mobile, open Files and Git as separate screens and switch devices from the Bot chat menu.

### Changed

- Git history keeps branch lines aligned with their commits across merges.
- Workflow steps appear in execution order. Bots can inspect, pause, and resume their own Workflows, and Workflow reports go to the initiating Bot or Session.
- The `pontia workflow retry` command has been removed. Use `pontia workflow show ID` to inspect a failed Workflow.

### Fixed

- Bot tools keep working after the device service restarts.
- Concurrent attempts to adopt the same native client subscription now create a single Session.
- Workflows can track Sessions that have no runtime ID.

## [0.9.9] - 2026-11-29

### Changed

- Session creation requests and Workflow profiles now require an explicit Agent Client.
- Pi Sessions use the `pi` executable. The `runtime.pi.tui_command` setting and `PONTIA_PI_TUI_COMMAND` environment override have been removed.
- The desktop Bot side panel opens to the todo list by default.
- Cloud settings ask for confirmation before revoking a session or removing a device.

### Fixed

- Session views redact the credential configured for each Session from its metadata.

## [0.9.8] - 2026-11-28

### Added

- Stage, unstage, discard, and commit changes, and pull or push the current branch from the Dashboard Git panel on desktop and mobile.
- Bots can search their own chat history.
- Use the Dashboard in Japanese.

### Changed

- The Session API replaces the inbox with separate endpoints for submitting messages and managing the queue. Queued messages appear above the composer and can be canceled before delivery.
- On mobile, the Session summary sits above the composer and routine updates no longer show toast notifications.

### Fixed

- The mobile Agent Client picker stays open while making a selection.
- The Git sidebar refreshes more efficiently.

## [0.9.7] - 2026-11-27

### Added

- Change the reasoning effort of a running Session with a slash command for Codex, Claude, Pi, and compatible ACP clients.
- Fork Claude Sessions while preserving their conversation history.
- Claude Sessions stream reasoning and show structured tool activity. ACP Sessions preserve permission requests, diffs, and plans and report connection diagnostics in the conversation.
- Preview MDX and SVX files as Markdown, including Markdown frontmatter.
- Self-hosted Edges using an IP address can proxy localhost previews.

### Changed

- Session interactions can carry multiple kinds of input.
- Dashboard notifications use a clearer layout and shared visual styling.

### Fixed

- Claude Sessions recover correctly after abnormal exits.
- ACP Session history preserves reasoning when replayed.
- Switching devices keeps the open Dashboard side panel and its selected tab.
- IP certificate Edges remain private, and Edge responses prevent search indexing.

## [0.9.6] - 2026-11-27

### Added

- Install supported Agent Clients from the CLI or Dashboard with prerequisite checks, live progress, verification, Pontia setup, and automatic enabling.
- When no Agent Client is ready, Dashboard guides you through installation, sign-in, and enabling before starting a chat or Bot.
- Deploy a self-hosted Edge directly on a public IPv4 or IPv6 address with an automatically renewed Let's Encrypt short-lived certificate.

### Changed

- The Git panel uses a denser file and commit layout with keyboard navigation across changes, history, and diffs.
- Bot context opens in a dedicated message timeline, and running Turns show their elapsed time live.

### Fixed

- Text and image previews accept files up to 5 MiB.
- Upload thumbnails remain available after sending, and large image search results no longer overload quote previews.
- ACP Sessions report the correct agent details during startup.
- Public self-hosted Edges owned by the signed-in account appear in both the available and owned Edge lists.

## [0.9.5] - 2026-11-26

### Added

- Search files and images shared in a Bot chat by name.
- Manage Codex, Kiro, and Grok subscription login from Agent Client settings.
- Self-hosted Edges can use custom domains after proving HTTPS ownership.

### Changed

- Chat composers show pending and sent files, images, and secrets as compact attachment tiles and cards, with a smaller drag-and-drop prompt.
- Agent Client settings use a two-pane layout, and desktop Session lists show each configured Client's name and icon.
- Dashboard side-panel state is reflected in the page URL, mobile navigation can open saved Bot messages while connecting, and Bot chats include navigation shortcuts.
- Bots remain visibly active until their Session becomes idle, and built-in Agent Profile descriptions are shorter.

### Fixed

- ACP Session history remains readable across replays and Session transitions, including Antigravity replays with a still-running step.
- Messages waiting for an unusable Bot Session are redelivered once through a replacement Session.
- Failed Bot notifications back off before retrying.
- Optional legacy Edge DNS owner configuration loads correctly.

## [0.9.4] - 2026-11-25

### Fixed

- Antigravity Sessions accept the next message after steering interrupts a prompt.
- The Dashboard shows an empty Git panel for Workspaces without Git metadata.
- Edge certificate validation proceeds as soon as any of several regional public DNS resolvers sees the expected ACME TXT record.

## [0.9.3] - 2026-11-25

### Added

- Review CLI credentials alongside browser sessions in Cloud settings and revoke individual credentials.
- Use literal double braces such as `{{name}}` in Session instructions.

### Changed

- Replying to an open todo from the Todo list or quoting it in Bot chat moves it to Resolved when the reply is delivered.
- After you approve `pontia init` in your browser, the same tab opens the newly registered device. During onboarding, Pontia also shows when a device search finishes with no results.
- Failed chat messages have a resend button beside them.
- Remote localhost previews open on a dedicated `pontia.run` domain. Public and private Edges automatically update preview DNS records and TLS certificates on upgrade. Devices verify preview access and let you configure exceptions to the default port restrictions.
- The Ivy homepage demo shows the updated Dashboard and describes file and dev server previews in chat.

### Fixed

- Claude Session history keeps completed Turns across context compaction. ACP Session history shows tool calls and their results, and live output keeps in-progress calls visible during long Turns.
- Workspace file inspection stays within the Workspace. Pontia protects local runtime files and sockets and keeps Bot tool credentials scoped to their Sessions.

## [0.9.2] - 2026-11-25

### Added

- Mark an existing Bot chat message as a todo or resolve it from the conversation. The Todo view separates pending items from recent activity grouped by day.
- Use `pontia profile templates` to browse the recommended Agent Profiles, including offline. Bots can guide you through creating your first Profile. All built-in templates enable YOLO mode by default.
- Bots can search their own chat history when recalling earlier conversations.

### Changed

- The desktop Git panel shows commit history on a timeline and distinguishes pushed commits from local commits. The preview sidebar remembers localhost pages as you switch tabs.
- On phones, Bot and Session chats use the same rich text command editor as desktop. Bot chats show quoted messages inside the composer and open images in the shared viewer.
- On phones, start your first Bot from the Chats tab. Workspace setup opens an available directory so you can choose where to work.
- Reopening the history of a finished Session is faster for ACP, Claude, Codex, and Pi.
- The Ivy demo on the Pontia homepage now walks through the Atlas sign-in flow and shows previews of a local dev server and an HTML file.

### Fixed

- Session file previews block sensitive paths. HTML file previews run in a stricter sandbox. The local Dashboard blocks localhost previews of its own ports.
- Restricted Codex and Claude Sessions preserve their isolation settings.

## [0.9.1] - 2026-11-25

### Added

- Open a localhost link in a desktop Bot or Session chat to see a live preview in the right sidebar. Switch between desktop and phone widths while keeping the conversation in view.
- Preview CSV and TSV files as tables and select a column to sort the rows. In JSON and YAML previews, expand or collapse branches to explore nested values.

### Changed

- Desktop chat sidebars slide open and closed while their contents keep the same layout. Desktop controls use the same rounded corners as on phones, and sidebar icon buttons and the scroll-to-bottom button are circular.
- On phones, the Bot chat header shows the Bot’s static avatar. The bottom status bar shows its current activity beside an animated avatar while it works.
- At startup, `pontiad` caches the model lists for enabled Agent Clients so the model picker can use them on first open.
- Explore six Bot cards on the Pontia homepage, from answering a Lead Bot’s questions to securely previewing local files and dev servers. The English and Chinese READMEs cover the same six workflows.

### Fixed

- On phones, status dots appear only for Sessions that have yet to exit. Session rows show the correct ACP client icon, including Antigravity (`agy`), and client icons keep their intended size in New Chat.
- Mobile header buttons stay circular even with long titles. In Chinese, the Bot reload message now explains that the next message starts a new Session with the latest configuration.

## [0.9.0] - 2026-11-25

### Added

- On phones, use the Chats, Sessions, Todo, and Device tabs to move around Dashboard. The Todo tab groups open items by Bot so you can reply, jump to the original message, or review recently resolved items.
- Explore the interactive demo on the Pontia homepage to see how you can follow agent work across devices from your phone.

### Changed

- On the mobile Sessions tab, filter the list by Workspace or Session status. In New Chat, choose a Workspace, Agent Client, model, and reasoning effort before sending your first message.
- In a Session on your phone, open file previews, Git diffs, and commit details in their own screens, then go back to the conversation.
- Open the Device tab on your phone to check connection status, manage Workspaces and Agent Profiles, or view downloads. In the public Dashboard, you can also switch devices from this tab.

## [0.8.16] - 2026-11-25

### Added

- Open a localhost link in the public Dashboard to preview an HTTP service running on the remote device. Previews also support WebSocket connections.
- Open an HTML file in the Dashboard Files panel to preview the page or switch to the Source tab to read its HTML.

### Changed

- On phones, Dashboard menus and dialogs fit the screen, New Chat selectors wrap, and saving an Agent Profile returns you to the profile list.
- In the desktop sidebar, active Bots show their current task and idle Bots use a single row. An icon indicates open todos.
- Online Edges receive an automatic update notification when a stable release is published.

### Fixed

- When a Codex Session exits, its attached terminal interfaces close automatically.
- When Pontia reconnects to an ACP Session during a Turn, Dashboard explains that history will reload after the Turn ends.

## [0.8.15] - 2026-11-24

### Changed

- Remote access automatically selects the lowest-latency reachable Edge.

### Fixed

- Edge starts successfully after upgrading from 0.8.13, without manually installing a verification key file.

## [0.8.14] - 2026-11-24

### Upgrade notes

- If you are upgrading from Pontia 0.8.12 or earlier, run `pontia setup claude` once after the upgrade on each machine that uses Claude Code.

### Added

- On Linux and macOS, run `pontia auto-update enable` to check for updates every six hours. Use `pontia auto-update status` to inspect the schedule or `pontia auto-update disable` to turn it off.
- Start an Agent Profile in Dashboard with one of four English-language presets: Researcher, Architect, Designer, or Coder. ACP templates use `client_key` to select the matching installed client.
- Choose YOLO mode for Agent Profiles that should run without approval prompts.
- Send `/reload` in an idle Bot chat to start a fresh Bot Session with your next message.
- Create Antigravity and Kiro Sessions with `mode: "yolo"` to run without approval prompts. They keep their usual tools, MCP servers, and skills.

### Changed

- Dashboard shows installed Agent Client versions in Settings. You can choose a model and its reasoning effort from the same picker.
- The Dashboard sidebar lists Bots first and offers context menus for Bots and Sessions.
- Changing an Agent Profile’s client, model, or reasoning effort notifies Bots that use the profile.

### Fixed

- When Edge rejects a Dashboard write because its access token has expired, Dashboard renews access and retries the write.
- On desktop, sidebar text stays on the same lines as the sidebar opens and closes. On phones, the sidebar slides in and out while the backdrop fades.

## [0.8.13] - 2026-11-24

### Upgrade notes

- **Claude Code:** On each machine that uses Claude Code and is upgrading from Pontia 0.8.12 or earlier, run `pontia update`, then manually run `pontia setup claude` once. On subsequent upgrades, `pontia update` automatically updates the managed Claude integration package to match Pontia.
- Upgrading clears existing Workflow records. Sessions and Handoff files are preserved.

### Added

- In the Git tab of a Session or Bot chat, open History to browse commits on any local or remote branch without checking it out. Select a commit to read its message, changed files, and diffs.
- Edit `USER.md` in Dashboard Settings > Memory > About you. Saving notifies every running Bot. If the file changed while you were editing, Dashboard prevents your save from overwriting the newer version.
- Choose a reasoning effort level for the default model in Grok Build, Antigravity, and Kiro. Session details show the level the client reports.

### Changed

- Start a Workflow from a Pontia Session to receive reports there when a node is blocked, a turn goes idle, the Workflow fails, or it completes. Use `pontia workflow terminate` to report a blocker and `pontia workflow show ID` for retry instructions. Workflow patches, replanning, and revision history have been removed.
- When creating a Session with `POST /api/v1/sessions`, replace `execution_policy` with `mode` (`default`, `yolo`, or `restricted`). Omit it to use the client’s normal settings. Workspace helpers now use those defaults.
- Restricted Bot Sessions use tighter tool and skill settings on their next launch. Restricted Claude Code Sessions offer only Read and Bash, and restricted Codex Sessions disable configured MCP servers. Preparing a Bot directory resets its Pi steering settings.
- Bots keep shared memories for lasting preferences, decisions, and facts that would be hard to recover. Routine task recaps stay in the chat history.
- The Context tab in Bot chats shows complete messages with their original line breaks and wraps long paths and URLs.
- On phones, the back button in Dashboard Settings returns to the last Bot or Session chat viewed on the device. Dashboard Settings uses consistent icons and shorter descriptions for Agent Clients and Bot deletion. Antigravity now has its own client icon.

### Fixed

- You can read a supported ACP client’s native conversation history after its Session exits.
- Antigravity Bots retain their instructions when a Session reloads. Restricted Antigravity Sessions can use the default OAuth token.

## [0.8.12] - 2026-11-24

### Added

- Choose the reasoning effort for supported Pi, Codex, and Claude Code models in New chat or the session creation API. Session details show the level the client reports. You can also set reasoning effort for Bots and Agent Profiles.
- Run Google Antigravity and Kiro in Sessions, Bots, and memory tasks. Both clients accept Session instructions and support steering a running Turn when available. Kiro also reports estimated context usage and shows manual and automatic compaction in the timeline.
- Drop files anywhere on the main panel of a Dashboard chat to attach them to your message.
- Open the Git tab in a Bot chat and choose a Workspace to inspect its changes.
- Administrators can use `scripts/set-edge-access.ts <edge-id> <public|private>` to change an edge's access after confirmation.
- Contributors can remove a merged development worktree, its branch, and its Cargo build cache with `scripts/remove-workspace`. New worktrees start with a fresh Cargo target directory.

### Changed

- In a Dashboard Session, the sidebar button at the top right opens a side panel with Files and Git tabs. Files linked in the chat open in the Files tab, which lists the Session's recently opened files when no file is open. The panel reopens on the tab you used last, and Alt G opens the Git tab.
- The Dashboard sidebar shows active Sessions by default. Select All sessions to include inactive ones. The Bot chat side panel remembers its last tab and whether it was open on wide screens.
- Bots prioritize preferences, corrections, decisions, and lessons that will affect future work when writing and organizing shared memories.
- The homepage Dashboard demo includes interactive Bot chats and a Session side panel for exploring files and Git diffs.

## [0.8.11] - 2026-11-23

### Added

- Bots can list, inspect, create, edit, and delete shared Agent Profiles with `pontia profile`, and look up available clients and models.
- In a Dashboard Bot chat, open the Search tab to find a message and jump to it in the conversation. Messages also show their send times.
- The Git panel in a Dashboard Session shows the Workspace's branch, staged and unstaged changes, untracked files, and conflicts. Select a file to read its diff.
- In Dashboard Settings, open Memory to search the memories shared by Bots on the device. The About you tab shows their shared `USER.md`.
- In a standalone Claude Code Session, you can answer single-choice questions and MCP forms with yes/no or multiple-choice fields in Dashboard. Tool approvals offer Allow once and Deny. When Claude suggests a reusable permission, you can also allow it for the rest of the Session.
- In an idle or interrupted Grok Session, use `/compact` to compact the context and see the checkpoint in the timeline.

### Changed

- Messages sent to a busy Grok Session, Bot, or helper join its current turn at the next tool or model transition. Grok starts a follow-up turn if the message arrives after the last transition.
- `config.toml` ignores unknown keys and tables instead of failing to load.
- `pontia down` and `pontia uninstall` list running agents started by Pontia. Use `--force` to terminate them before stopping the service.
- You can run `pontia update` while Sessions are busy or have messages waiting for delivery. Agents continue working when the service restarts.
- In Claude Code Sessions, context usage reflects the latest model reply. Compaction dividers show the token counts before and after compaction when Claude reports them.
- In Session and Bot chats, file cards appear where the agent placed the attachment in its reply. Download and More use matching icons in file rows and matching translucent buttons on image tiles.
- When a Session ends during a Turn, Dashboard shows that Turn as interrupted.
- Bots pass your task requirements to helpers, including where to work and how to deliver the result when specified.
- On the Agent Clients page, “Restore inheritance” is now called “Restore default”.
- The homepage’s “Shows its work” story follows a helper Session as a user checks its progress and asks for a change.

### Fixed

- Pi, Claude Code and ACP can reconnect after a temporary-file cleaner removes the control socket. If an agent’s control protocol is incompatible with pontiad, Dashboard explains that the Session must be restarted.
- Claude Code Workflow nodes can submit their results with `pontia workflow submit`. Claude Code Bots continue responding when a new message interrupts them after a tool call.
- Messages sent during a Codex Turn stay visible in Dashboard as the conversation updates.
- `pontia down` and `pontia uninstall` exit with an error if the running service rejects the CLI's credentials. ACP Sessions that exit during cleanup no longer restart automatically.
- The shortcuts for focusing the message input and opening keyboard help now work in Bot chats.
- For Workspaces outside a Git repository, the Session header shows only a placeholder in the branch field.

### Removed

- Removed the `GET /api/v1/update/blockers` endpoint.
- Removed Agent Client configuration overrides: the JSON editor and effective configuration on the Dashboard Agent Clients page, `pontia client set`, and the `config_overrides` and `effective_config` fields of the Agent Client API. `PATCH /api/v1/agent-clients/{client}/{key}` now accepts only `enabled`. Upgrading deletes saved overrides.

## [0.8.10] - 2026-11-23

### Fixed

- `pontia init` and `pontia up` save the terminal's `PATH` in the systemd or launchd service, so agents started by pontiad find the same commands as your terminal. Relative and duplicate directories are skipped. On macOS, Pontia no longer adds its own default directories to the service `PATH`. Run `pontia up` again after changing `PATH`.

## [0.8.9] - 2026-11-23

### Added

- New Bots greet you in your Dashboard language and can fill in an empty description with `pontia bot set-description` once they understand their role. You can edit or clear the description in Bot settings.

- Grok Build can run device Bots, helpers, and dreaming sessions with restricted native tools. Messages sent to a busy Grok Bot or helper are queued until the current turn ends.

- Agents and Bots attach files to a reply with an attachments block, a fenced code block with the language `attachments` and one absolute path per line. Dashboard shows the files as one card below the reply in Session chats and Bot chats, with the same download, preview and quote actions as before. The built-in Session, helper and Bot instructions describe the block and Markdown file links.

- Each Bot receives its own description as its identity when a new Bot Session starts.

- In Dashboard, the Files tab of a Bot chat's side panel lists the last 10 files you opened in that Bot chat on that device. Click one to open it again, or clear the list.

- In Dashboard, Bot chats show a scroll-to-bottom button after you scroll up, like Session chats.

- Bots can use `pontia bot link-message` to connect an unquoted user message to up to five earlier messages in the same chat. These links appear in message context and Session handoffs.

### Changed

- Pi, Claude Code and ACP report completed Turns after pontiad reconnects, including Turns that finish during an outage. After a restart, pending approvals can be answered again once the client confirms the request. Unconfirmed approvals expire after 60 seconds.

- Repeated permission requests reuse the original Interaction. When storage is temporarily unavailable, a blocking permission request appears after its registration and blocked event can both be saved. Conflicting replays cancel the pending approval, and later selections report that it has expired.

- In Dashboard, the Todo button at the top right of a Bot chat shows only its icon, with the number of open todos as a badge.

- In Dashboard, each todo in a Bot chat shows Context on the left and Ignore, Quote and Reply on the right. Ignore marks the todo as done. Quote adds the todo as a quote above the chat input. Reply opens a box under the todo, so you can answer without leaving the list. The answer appears in the chat with the todo quoted.

- In Dashboard, the Bot chat message menu item that marks an open todo as done is now called Ignore, matching the Ignore button in the todo list. The confirmation after ignoring a todo now reads Ignored.

- In Dashboard, the Session chat actions menu next to the input lists New chat first, then Rename, Pin and Archive, then Compact context, with Exit in its own group at the bottom.

- In Dashboard, Bot chat messages and attached files show their **⋯** actions button on desktop while you hover over them or focus them with the keyboard. Phones still show it all the time. The menu item that quotes a whole message is now called Reply. Quote is still the name for quoting a selection, a file or an image.

- In Dashboard, Bot chat errors for a failed send, a failed message retry, or a failed refresh now appear as a toast with a Retry button instead of a line above the input. Chat input errors after sending attachments also appear as a toast.

- The homepage combines the two Bot sections into one. Pick one of nine Bots to watch a Bot feature play out: keeping context across days, turning decisions into todos, reporting a failed agent, choosing agents by Agent Profile, working in separate git worktrees, learning your preferences, sending files, switching devices, and keeping agents running through a pontiad restart.

- In Dashboard, the Agent Profiles page has its New profile button at the top right, as on the Agent Clients page, and its edit form shows Delete next to Save on the right. Model pickers in Agent Profiles, Bot settings and the new-chat toolbar now look like the client picker.

- In Dashboard, a button next to the sidebar device menu switches back to the previously used device. Alt+M now does the same instead of cycling through devices.

- Bots with a live Session receive workspace registrations, Agent Profile creations, deletions and description changes, and their own todo updates in three-second batches. Reopening a todo for an offline Bot takes effect in its next handoff.

- Bot system notifications start with `Source: System Notification` and identify the source helper with `Helper Session:` when present. The message body follows immediately, without a notification ID or blank line.

### Fixed

- Grok Build receives Session instructions through its native rules (`_meta.rules`) when it does not advertise ACP system prompt support. The instructions persist when the Session resumes.

- Closing an ACP Session now discards late output and permission requests after the Agent confirms the close. If the close fails, the active Turn can still finish.

- Repeated ACP Session, Turn and permission event reports return their original acknowledgement. Conflicting permission reports no longer delay later updates.

- Claude Code can repeat a Session or Turn report and receive its original acknowledgement without duplicating history.

- Pi can repeat an event report after reconnecting and receive its original acknowledgement. Repeated Turn endings and Session exits appear once in history. Bots receive one notification when a helper Turn fails or its Session exits.

- Dashboard keeps working when the browser blocks or fills its local storage. Theme, language, file preview width and Bot quote drafts then last only until the page closes.

- In Dashboard, "Back to chat" in settings returns to the Bot chat or Session chat last opened on the current device, also after reloading settings. It opens New Chat when that Bot was deleted, or that Session is missing or archived.

- Dashboard and helper listings report when a running Session loses its Client connection. An explicit close can now stop its dedicated agent process and confirm exit.

- Closing a Claude Code Session on macOS now confirms when the host has exited, even if the system process list is incomplete.

### Removed

- Removed `pontia send-file`, the `POST` and `GET /api/v1/sessions/{session_id}/files` and `GET /api/v1/sessions/{session_id}/files/{file_id}/content` endpoints, the `session.files_shared` event, and `shared_files` entries in Bot timelines. Upgrading deletes recorded file shares and their events, so earlier file cards no longer appear, and earlier quotes of those files show as plain text. In Dashboard, the Shared files item is gone from the Session chat actions menu.
- Removed OpenCode, custom ACP clients, and ACP launch overrides from the Dashboard and CLI. Pontia now runs Grok Build with `grok agent stdio`. Install `grok` on the Pontia service user's PATH.
- Removed the `[acp]` section from `config.toml`. Existing sections are ignored. Running sessions can reconnect, but sessions for removed agents cannot resume after their agent process exits.

## [0.8.8] - 2026-11-22

### Added

- In Dashboard, users can mark Bot todos done, undo the change, and reopen their own recently resolved todos. The Bot receives a notification for each change.

- Bots can mark replies as todos and close them with a follow-up message. Dashboard lists open todos with actions to quote a reply or view its context.

- Bot chat messages now have a Context view for following quoted messages and replies linked with `pontia bot send-to-user --related-to ID`.

- Dashboard shows context window usage for ACP Sessions when the Agent reports it.

### Fixed

- Resuming an ACP Session restores its previous model when the Agent loads a different default.

## [0.8.7] - 2026-11-21

### Changed

- New Bot message quotes keep at most 2,000 Unicode characters, followed by an ellipsis when shortened. The composer and sent message show the same excerpt and retain the link to the full message.

- Dreaming and deep memory retrieval Sessions close automatically when their round finishes. Retrieval helpers reply before closing; Bots no longer need to close them. Stuck Dreaming rounds are cleaned up before the next hourly round.

### Fixed

- Bot status and messages load faster in Dashboard when the Bot has many past helpers.

## [0.8.6] - 2026-11-21

### Added

- Claude Code Sessions support manual context compaction and show compaction progress and completion in Dashboard. After compaction, readable messages remain available while earlier content is marked as compacted.
- `pontia bot helper compact --session-id ID` starts context compaction for an idle or interrupted helper owned by the current Bot when its client supports manual compaction.
- Opening the Dashboard in a new tab or app window returns to the last Session chat or Bot chat viewed on that device. Links to other pages, reloads, and New Chat opened later in the same tab are unchanged. A Session or Bot that no longer exists opens New Chat instead.
- `pontia send-file` accepts several paths and shares them as one card in the Session chat and Bot chat. If any path is invalid, nothing is shared and the error names that path. The command prints one file ID per line.
- A card of several files lists each file with its own download, preview, and status, and **Download all** starts a separate download for every file that still exists. Cards of more than six files show the first four until expanded. When every file is a PNG, JPEG, GIF, or WebP image of 20 MiB or less, the card shows the images as a mosaic and can switch to the list.
- In a Bot chat, right-click or press and hold one file or image of a card to quote or download it. Quoted images show a thumbnail, and jumping to a quote expands the card to show the quoted file.

### Changed

- Bots respond before acting, use a fresh helper for each task, and close helpers when their tasks finish. They may run up to three quick checks outside `pontia` per reply; writes outside `pontia` are delegated to helpers.
- Bot handoff context uses lists for Workspaces, roots, memories, Agent Profiles, helpers, and recent chat. Historical content remains separate from instructions, with the same memory and chat budgets.
- On phones, the Bot page top bar no longer has a **More** menu. Tap the Bot name to open its settings, where **Delete Bot** is at the bottom. A downloads button appears in the top bar while downloads are in progress or failed.
- The image viewer pages only through the images of the card it was opened from, skipping images that no longer exist. A single shared image opens without paging. Previously the Session chat paged through every shared image and the Bot chat did not page.
- The Session chat shows one card per `pontia send-file` call instead of grouping every file of a Turn together.
- The `POST /api/v1/sessions/{session_id}/files` request takes `{"paths": [...]}` and returns the share ID and its files. The `session.file_shared` event is replaced by `session.files_shared` with `share_id` and `file_ids`, and Bot timelines return `shared_files` entries.
- Bot chats open with the latest messages saved in the browser and then update from the device, so recent messages stay visible while offline or on a slow connection. Deleting a Bot also removes its saved messages from the browser.

### Fixed

- Temporary helpers automatically restore and reactivate `~/Pontia` if its Workspace was removed or disabled, without restarting the Bot.
- On phones, pressing and holding Bot chat message text selects it with the system selection handles, and **Quote** appears below the selection. The message menu opens from the **⋯** button next to each message or file; **Select text** is removed.
- Bot chat loading placeholders use the same gray surface for user and Bot messages.

## [0.8.5] - 2026-11-21

### Added

- Bot chat messages and shared files have a menu: right-click on a computer, press and hold on a phone, or select part of a message. **Quote** adds the message, selection, or file above the composer, and **Copy** copies the message or selection. The Bot receives the quote as a `<user_quote>` element before the message text, with the full quoted text. Clicking a quote in a sent message scrolls back to the original, loading older history when needed.
- Bots can be deleted from the Dashboard: use **Delete Bot** at the bottom of the Bot settings, or in the top bar's **More** menu on phones. Deletion permanently removes the Bot's chat history, its links to helpers, notifications, and Workspaces, and its directory under `$PONTIA_HOME/bot`. Memories, `USER.md`, and Workspaces are kept. A Bot that is working or has open helpers cannot be deleted; the confirmation lists the open helpers to close first. Deleting the last Bot pauses dreaming until a new Bot is created.
- `pontia remote edit` can switch Edge interactively while keeping the device identity and Dashboard URL. Each prompt defaults to the current value; unchanged settings leave the service running. Edge changes restart a running managed service and report when a manual restart is needed.

### Changed

- Session chats use the same file bubbles as Bot chats, with inline image previews, download progress, cancellation, and retries. Session images can still be browsed together in the image viewer.
- The homepage shows a Bot taking one request, splitting it across three agents, and reporting back when the work is done, in place of the section listing individual agent Sessions.
- Messages from a Bot to its helpers no longer include the Bot Session ID.
- Bot, memory retrieval, and dreaming Sessions no longer automatically load user skills. Ordinary helpers retain their existing skill loading.
- Bots use `pontia` commands, read only known file paths, and delegate exploration and system changes to helpers, with at most one external read-only lookup per input.
- Bot chats show a skeleton of the conversation and composer while loading, instead of a loading message.
- The Downloads dialog lists only downloads in progress and failed downloads. Finished downloads leave the list, failed ones can be retried or dismissed, and the dialog closes when the list is empty.
- Shared files and local file links open the text preview panel only for text and code files and files without a known extension; images still open in the image viewer. Videos, audio, PDFs, archives, and Office documents are download-only, and clicking a local file link to one of them downloads it. Session chats and Bot chats use the same rules.
- The self-hosted edge deployment page shows the generated command and the retry command in the same code blocks as the Cloud docs, each with its own copy button.
- The Dashboard's Agent Profiles page uses the same list-and-editor layout as Agent Clients. New Profiles suggest an ID from their name, editing shows the ID with a copy button, and Delete is at the bottom of the editor and asks for confirmation.
- The Dashboard requires a client and a model for every Agent Profile it saves, so each saved Profile can be offered to Bots.
- **Breaking:** New Agent Profile IDs must start with a lowercase letter or digit and contain only lowercase letters, digits, `.`, `_`, and `-`. Existing Profiles keep their IDs and can still be edited, used, and deleted.

### Fixed

- Device login no longer fails when the login service closes an idle connection between approval checks.

## [0.8.4] - 2026-11-21

### Added

- Bots see the Agent Profiles that can start a helper, with each Profile's name, description, client, and model, so they can pick one with `--profile-id` without querying the device.

### Changed

- The homepage now presents example agent Sessions and remote control features, including terminal synchronization and end-to-end encryption.
- Bot file messages show file-type icons and download progress, with inline image previews and a preview panel for text files.
- Quick start guides now use three steps: install Pontia, initialize the device, and open the Dashboard. Platform guides include service startup instructions.
- Bots delegate worktree creation to their helpers.
- Bot work status now shows message processing first, then the title of the newest busy helper, and disappears when idle. Memory retrieval and dreaming do not count as background work. Bot chats and sidebar activity update as helper Sessions change.
- **Breaking:** `pontia bot send-to-user` no longer accepts `--working-on`, and its API no longer accepts `working_on`. Bot records no longer expose that field; chat and message-page responses replace `processing` with `status` (`processing`, `working` with a title, or `idle`).
- **Breaking:** `pontia bot helper create` requires a nonempty `--title`, and the helper creation API requires `title`. Memory retrieval is unchanged.
- Bot chat messages scroll beneath the transparent top bar, and the work status above the composer is larger and easier to read.
- `pontia bot helper create` without `--profile-id` starts a general helper that uses the Bot's current client and model. Bots no longer create a `<bot_id>-helper` Agent Profile, so changing a Bot's model in its settings also applies to new helpers. Existing `<bot_id>-helper` Profiles remain ordinary Profiles and can be deleted.

## [0.8.3] - 2026-11-20

### Added

- `pontia bot helper create` accepts `--title TEXT` to name the helper's Session in the Dashboard.

### Changed

- Bots now start deep memory retrieval with `pontia bot memory retrieve`. This replaces `pontia bot helper retrieve` and removes the retrieval option `--profile-version` and its API field `profile_version`. Dreaming and deep retrieval now use built-in instructions. Deep retrieval uses the requesting Bot’s client and model. Dreaming uses those of the oldest Bot on the device.

## [0.8.2] - 2026-11-20

### Added

- The chat composer offers `/pin` and `/archive` to pin, unpin, archive, or unarchive the current Session.
- Files pasted into the chat composer are attached to the message.
- The file preview panel previews shared text files.
- Bot avatars animate while the Bot is working, and the Bot work status text shimmers.

### Changed

- `pontia bot helper create` now requires either `--workspace-id ID` for project work or `--temporary NAME` for a one-off task. Bots prepare the default Workspace at `~/Pontia` and keep each temporary task’s files in `~/Pontia/NAME`.
- `pontia update` and `pontia uninstall` now list blocking Sessions by title, Agent Client, and Workspace with a plain reason, instead of Session IDs.
- `Alt+M` switches devices from any Dashboard page, not only New chat.
- The mobile top bar menu shows Downloads only when there are downloads, with a badge counting them.
- When Bots exist, the create Bot button moves to the Bots sidebar group header.
- Creating a Bot no longer asks for a description; edit it later in Bot settings.

### Fixed

- `pontia update` updates an npm-installed Pi extension with `pi update` instead of reinstalling it.
- Swiping left closes the mobile sidebar; previously it closed on a right swipe.
- Mobile top bar buttons leave a gap below the top edge of the screen.

## [0.8.1] - 2026-11-20

### Added

- Bots can start helpers in an active Workspace with `pontia bot helper create --workspace-id`, and `pontia bot helper list` shows each helper's Workspace ID or unbound status. Bots reuse helpers only within the same Workspace.
- Bot chat shows a processing status until the Bot replies.

### Changed

- Bot chat renders Bot replies as Markdown and hides the message feed scrollbar.

### Fixed

- Starting a Session in a Workspace whose directory is missing reports that the Workspace directory is unavailable.

## [0.8.0] - 2026-11-20

### Added

- Device Bots: create persistent, device-level Bots backed by Pi, Claude Code, or Codex, with customizable avatars, model selection, file uploads, and onboarding that does not require a Workspace first. Bots share device memory organized in hourly background dreaming rounds, coordinate work through durable asynchronous helpers, and rotate their underlying Session automatically at context and idle limits.
- Choose the model when starting a new Session, with each Agent Client exposing its model catalog and default model. ACP Agents discover available models before Session creation.
- Claude Code Sessions report context window usage and support custom Agent Profiles with static system prompts.
- ACP Sessions inject Agent Profile instructions when the ACP Agent supports it.
- Added a Claude Code guide to the Cloud documentation, introduced Bots on the Cloud homepage, and added a Simplified Chinese README (`README.zh-CN.md`).

### Changed

- New chat displays the device, Agent Client, Workspace, and model selectors as an inline toolbar and selects the Agent Client's default model automatically.
- In New chat, use `Alt+C` for the next Agent Client and `Alt+Shift+C` for the previous one. This avoids the `Alt+A` conflict with WeChat.
- On phones, the Dashboard top bar groups chat actions (New Chat, rename Session, and edit Bot) into an overflow menu and enlarges header and sidebar touch targets.
- `pontia status` and `pontia doctor` show a spinner while they check the cloud login and remote registration.
- `pontia setup codex` writes shell `PATH` setup to `env.sh` or `env.fish` so Pontia's Codex launcher directory stays first in `PATH`, and `pontia doctor` warns when `PATH` precedence is shadowed.
- Cloud and the README use a dedicated dark Codex logo.

### Removed

- Removed in-session model switching; choose the model when starting a new Session.

### Fixed

- `Alt+M` switches devices on device-scoped New chat pages.
- Pressing the New Chat button in the sidebar preserves its text color.
- Codex restores Session observation after an interrupted TUI continuation.

## [0.7.16] - 2026-11-18

### Added

- New chat has keyboard shortcuts to switch the device (`Alt+M`), Agent Client (`Alt+A`), and Workspace (`Alt+W`). Add `Shift` to go back.
- Local file links in the Dashboard file preview open in the same sidebar, with a back button that restores the previous reading position. Relative links resolve against the previewed file, or against the session Workspace in chat messages. Heading anchors scroll to the heading, and local image links open in the image viewer.
- The file preview sidebar can be resized and has a refresh button.
- The image viewer pages between the images shared in a Session.
- Codex answers to agent questions appear as answered questions in the conversation.
- Edge settings in Cloud show the version each Edge is running. The public Edge `/healthz` endpoint returns `ok` for availability checks.
- The Cloud site slogan is translated into Simplified Chinese, Japanese, and Portuguese.

### Changed

- On phones, the sidebar opens full screen and closes after navigation. The top bar buttons are larger, and New Chat sits next to downloads.
- The shortcut help shows alternative keys for the same message input action on one line.
- The file preview shows clearer loading, empty, and error states.

### Fixed

- Pinned Sessions no longer also appear in the recent list.
- The agent status stays next to the latest Turn instead of below the conversation.

## [0.7.15] - 2026-11-18

### Added

- The Dashboard previews text files in a right sidebar.
- New chat remembers the last Agent Client you used.
- The shortcut help lists message input shortcuts.

### Changed

- Project directories must be activated as Workspaces before terminal clients connect, Sessions are created, or Workflows run. Codex runs natively in directories that are not active Workspaces.
- The download center no longer shows a description.

### Fixed

- The Dashboard keeps remote device connections, retries the device list after network failures, and retries reads after device access expires.
- Git status refreshes when you open a chat or click the Session metadata.
- Codex user messages no longer appear twice after history is rebuilt.
- Pi keeps the inbox message identity when Pontia input is delivered after a Turn ends.

## [0.7.14] - 2026-11-17

### Added

- The Dashboard is available in Chinese, with a language preference.
- Claude Code and ACP agents accept steering messages from the Dashboard. ACP agents without steering support queue the message instead.
- Pi supports steering and delivery shortcuts in the inbox.
- `pontia init` and the Dashboard detect installed agent clients, and the Dashboard can set them up through the CLI.
- The Dashboard downloads local file links with inline progress, and downloads keep running across page navigation.
- The conversation shows context compaction progress.
- Shared images open in a fullscreen viewer with zoom.

### Changed

- The conversation shows each Turn's output and steering messages in the order they happened.
- The shared files dialog shows files as a borderless list.

### Fixed

- Queued messages stay in the inbox until they are delivered.
- Switching devices in the Dashboard restores the last chat.
- Chat navigation shortcuts follow the sidebar order.
- The chat ruler no longer grows past its maximum height or shows a scrollbar.
- `pontia update` refreshes installed Pi integrations even when Pontia is already up to date.

## [0.7.13] - 2026-11-16

### Changed

- Pontia Edge checks for automatic updates every 10 minutes instead of hourly.

### Fixed

- Pi applies the Agent Profile system prompt on the first prompt of a new Session and after switching Sessions.
- The Dashboard uses the same conversation skeleton everywhere a conversation loads.
- Dashboard progress bars no longer jump when the total becomes known.

## [0.7.12] - 2026-11-16

### Added

- `pontia uninstall` removes Pontia integrations, shell configuration, and autostart services.

### Changed

- Pi Sessions started directly in a terminal connect to Pontia without `tmux`.

### Fixed

- The Dashboard keeps the conversation visible while it reconnects.
- The Public Dashboard shows cached devices while it refreshes them in the background.
- Switching Sessions in the Dashboard restores cached history right away.
- Pi no longer initializes the Pontia extension twice when it is loaded more than once.

## [0.7.11] - 2026-11-15

### Added

- `pontia completions <shell>` prints shell completion scripts, including Client names for `pontia setup`.
- The mobile Dashboard has a new chat button in the top bar.

### Changed

- Claude Code is set up with `pontia setup claude`.

### Fixed

- The Public Dashboard reconnects to device event streams without showing the device as offline.
- Restored chats scroll to the latest message after the Session loads.
- Submitted chat messages stay visible while the transcript loads.
- Codex tool calls display correctly in the Dashboard.

## [0.7.10] - 2026-11-14

### Fixed

- The Public Dashboard keeps its encrypted connection to a device when you reload the page.
- Session titles set by the Client now replace titles taken from the first message.

## [0.7.9] - 2026-11-14

### Added

- Claude and ACP Sessions can switch models in the same conversation with `/model` in the message composer.

### Changed

- Running `pontia init` again now checks and repairs the installation. Later runs default to the enabled Clients, keep the settings of unchecked Clients, and reuse healthy integrations.
- `pontia init`, login, and device registration output is easier to read.
- The Dashboard shows the Pontia mascot with loading and offline states on every page while a device connects or is offline.
- The Cloud site remembers the selected language and opens pages in that language.
- The Cloud site slogan is shown in English for all languages.

### Removed

- Removed the built-in Kimi CLI ACP entry.

### Fixed

- Opening and closing the Codex TUI without sending a message no longer creates a Session.
- Codex sessions started through Pontia now open in the directory where `codex` was launched.
- Codex history messages now keep their timestamps.
- The Codex daemon keeps running after its autostart unit exits.
- Messages sent to a resuming Session are now delivered once the Session is ready.
- On the Dashboard's new chat page, you can switch to another device while the current device is still connecting.
- The Dashboard error page now shows a centered "Page not found" message for missing pages and the actual error for other failures.

## [0.7.8] - 2026-11-13

### Changed

- The Dashboard now asks search engines not to index its pages.
- Updated the Codex and OpenCode icons in the Dashboard and on the Cloud site, with an OpenCode icon for the dark theme.

### Fixed

- Pontia now detects device connections that stop responding without closing, instead of leaving them open.
- Signing in from a translated Cloud page, including Account settings, now returns to the page in the same language.
- Chinese and Japanese pages on the Cloud site now use fonts suited to those languages.

## [0.7.7] - 2026-11-13

### Added

- Added `npx @pontia/cli install`, which installs `pontia` and `pontiad` from npm without running `pontia init`.
- Added `pontia client list --json` for the full entries, including IDs and effective configuration.
- The Cloud site is now available in Chinese, Japanese, and Brazilian Portuguese, with a language switcher in the header.

### Changed

- `pontia client list` now prints a table by default.
- `pontia setup [CLIENT]` now enables the selected Clients after the Pontia service starts.
- `pontia --help` now lists agent tools such as `send-file` and `workflow` in their own section.
- The install scripts no longer require `jq`.

### Fixed

- Codex threads started, resumed, or forked through the Pontia launcher now have the Pontia session environment, such as `PONTIA_SESSION_ID`, from the first input.

## [0.7.6] - 2026-11-12

### Added

- Added installing Pontia with `npx @pontia/cli init`. `npx @pontia/cli update` runs `pontia update`.
- Added a dark theme to the Dashboard, selectable as System, Light, or Dark in the new Appearance settings.
- Added dark mode to the Cloud site, with a theme selector in the header.
- Codex sessions now use the thread name set in Codex as their title.
- Added blog posts comparing remote-control options for coding agents and on self-hosted relay encryption.

### Changed

- Session titles now prefer a manual rename, then a title from the client, then the first prompt.
- Messages with uploaded files now tell the agent the files are temporary and should be copied into the workspace if needed.
- The documented macOS minimum is now 13.5.

### Removed

- Removed opening Codex sessions in a Pontia-managed Codex TUI, along with the `runtime.codex.tui_command` setting.

### Fixed

- Codex sessions opened through the shared Codex daemon now stop being managed when the Codex client unsubscribes or disconnects.
- Session titles generated from a first prompt with uploaded files now use the prompt text instead of the upload markup.
- Improved Dashboard dark mode contrast for buttons and text.
- The device approval button on the Cloud site is now on the right.

## [0.7.5] - 2026-11-12

### Added

- Added `pontia setup [CLIENT]` to install or repair the recommended integration for pi, Codex, or Claude Agent without changing Client enablement.
- The public Dashboard now guides you through connecting your first device.
- The Cloud site's `llms.txt` now includes blog posts and is linked from the footer.
- Added blog posts on coding agent phone notifications and remote access, and expanded the DIY setup sections of existing posts.

### Changed

- Signed-out users of the public Dashboard are now redirected to sign-in.
- Redesigned the Cloud sign-in page.
- The chat page no longer shows the Agent Profile status label above the timeline; profile errors are still shown.

### Fixed

- Workflow replanner sessions keep their workflow context after a restart or resume.

## [0.7.4] - 2026-11-11

### Added

- Added editing an earlier prompt in Codex sessions. Saving the edit creates an independent session with the history before that prompt and sends the replacement there; the original session is kept.
- Codex threads opened through the shared Codex daemon, including from the Pontia Codex launcher, now appear as Pontia sessions.
- Codex sessions now show context usage and load their history from Codex.
- Added automatic cleanup of uploaded files, configured in the new `[uploads]` section.
- Added a blog to the Cloud site.

### Changed

- Uploaded files now appear above the user message, and pending attachments above the composer input. Upload errors are shown as toasts.
- The chat status bar now shows the agent client icon first and no longer shows the control connection state.
- Agent profile system prompts are now applied once when a session is created.
- Expanded the Cloud docs to cover Claude Agent, ACP agents, and recent Dashboard features.

### Fixed

- An idle session's chat no longer loses its visible history.
- In the public Dashboard, New Chat now opens on the active device.
- Dashboard components now play their open and close animations.

## [0.7.3] - 2026-11-11

### Added

- Added a social share image to the Cloud homepage.

### Changed

- Redesigned the Cloud homepage around an interactive Dashboard demo, with feature, integration progress, open source, and FAQ sections.
- Shortened `pontia` command help text.

### Fixed

- The chat page now shows a single conversation skeleton while a session loads.
- The public Dashboard's device loading screen now matches the connecting screen.

## [0.7.2] - 2026-11-09

### Added

- Added `pontia doctor`, which explains service, configuration, login, and remote-registration checks and suggests repairs.
- Added the signed-in Cloud account and the account's device list to the public Dashboard's common settings.

### Changed

- `pontia status` now shows the data directory, local service health, signed-in user, remote handle, and selected edge. `pontia remote status` has been removed; use `pontia doctor` instead.
- The public Dashboard sidebar now has a device switcher above a single session list, and the selected device applies to the whole Dashboard. Device selectors are hidden when only one device is available.
- Redesigned the workspace browser as a file browser with a toolbar, breadcrumb path, and a sidebar listing active and unavailable workspaces and roots.
- Redesigned settings navigation: settings sections replace the session list in the main sidebar, and phones switch sections from tabs in the top bar. Agent Clients settings now show a client list next to a detail view with an enabled switch and side-by-side override and effective configuration.
- Simplified the connecting and device unavailable screens of the public Dashboard.
- Exiting a Codex session now stops and unloads its thread in the shared Codex daemon.

### Fixed

- Edge updates no longer fail when the restarted service has not yet started the updated executable.
- Workspace availability is now checked by the backend instead of the Dashboard.
- The new chat target selector lists only enabled Agent Clients.

## [0.7.1] - 2026-11-08

### Added

- Added an animated mascot to the Cloud homepage hero.

### Changed

- The public Dashboard now connects to all of an account's devices at the same time. The sidebar lists sessions grouped by device, and the new chat page and settings have a device selector. The separate Devices page has been removed.
- Browser connections to Edge now require a one-time admission ticket issued by Cloud.
- Hid the chat title in the top bar on phone screens, and made the single-line chat composer more compact on phones.
- Improved Cloud documentation navigation on phones, and made wide documentation tables scroll horizontally.

### Fixed

- Queued Inbox messages sent during a manual `/compact` until compaction finishes.
- Kept sent messages visible in Dashboard chats until the agent's own history loads, so the page no longer jumps back to the previous turn.

## [0.7.0] - 2026-11-08

### Added

- Added an optional Pontia Codex launcher to `pontia init`. When enabled, interactive `codex` commands in new shells connect to the Pontia-managed Codex daemon, so those sessions appear in Pontia. Other Codex subcommands run the original executable unchanged.
- Added context compaction checkpoints to Dashboard chats, and a `/compact` command to compact a session's context manually.
- Added message times to Dashboard chats.
- Added renaming a session from its title in the chat top bar.

### Changed

- `pontia init` now prints shell activation instructions when it finishes.
- Shortened the composer placeholders so they fit on phone screens, and reduced the top bar title size.
- Shortened the warning shown when some history cannot be associated with a turn.

### Fixed

- Kept tmux sessions running when the Pontia service restarts or stops under systemd.
- Made chat shortcuts work on the public Dashboard and while the composer is focused, including Option shortcuts on macOS. The shortcuts dialog shows ⌘/⌥ on Apple platforms and Ctrl/Alt elsewhere.
- Showed the duration of failed turns.
- Adapted the Pi extension to Pi 1.5.0, and recorded editing or replaying input in Pi as a new turn.
- Accepted Dashboard release archives that contain a root directory entry.

## [0.6.15] - 2026-11-07

### Changed

- Moved file uploads in Dashboard chats to a + button in the composer, and moved the shared file list into a dialog in the chat actions menu. Files shared during a turn appear as cards at the end of that turn.
- Kept the chat composer on one line while the draft fits, and gave the new chat page the same composer with compact agent client and workspace selectors. Agent clients show their brand icons.
- Made the chat top bar float over the conversation, moved the sidebar toggle next to the Pontia brand, and moved the shortcuts button to the sidebar footer.
- Replaced the always-on connection icon with a toast shown after 3 seconds of lost connection. Toasts now appear at the top center.

### Fixed

- Stopped Inbox panels from flashing when sending a message. Messages sent to an idle session no longer also appear in the Inbox queue, and queued messages are listed in delivery order.
- Showed the configured display names for Pi and Codex in new session options.
- Showed the plain New Chat icon in the collapsed sidebar.

## [0.6.14] - 2026-11-05

### Added

- Added file attachments to Dashboard chats. Uploads are end-to-end encrypted over remote access, resume after interruptions, and support files up to 1 GiB.
- Added `pontia send-file PATH` for agents to share a file with the user of the current session. Shared files appear in the session chat in Dashboard and can be previewed or downloaded, up to 1 GiB.
- Exposed the current Pontia session ID to commands run by Codex, ACP, Claude Agent, and Pi sessions through `PONTIA_SESSION_ID`.
- Added an animated mascot to the Dashboard new session page.

### Fixed

- Kept tmux session bindings working when Pontia runs in the C locale.
- Omitted inline image data from Pi session history so pages with images load within the response size limit.

## [0.6.13] - 2026-11-03

### Changed

- Refreshed the Pontia logo and favicon in the dashboard and on the website.
- Switched the dashboard and website to rounded corners on buttons, inputs, cards, dialogs, menus, and other controls.
- Changed session detail and workspace selector icons in the dashboard to neutral colors.
- Updated the dashboard screenshot on the homepage.

## [0.6.12] - 2026-11-03

### Changed

- Reduced Pontia download sizes by distributing the Claude Agent client separately as `@pontia/claude-client`. Selecting `claude-agent` during `pontia init` downloads the client and SDK dependencies from npm; Node.js LTS, npm, and internet access are required for first setup.
- Reuse the installed Claude Agent client across Pontia updates. The client can be updated separately using the [Claude Agent setup guide](docs/claude-agent.md).

## [0.6.11] - 2026-11-03

### Fixed

- Keep other devices connected when removing a device from the same account.
- Skip updates when the installed Pontia version is newer than the stable release.
- Fix Claude Agent startup when Pontia's data directory has a long path, including on macOS.
- Report Claude Agent startup errors without exposing private paths or credentials.

## [0.6.10] - 2026-10-31

### Changed

- Bundled the Claude Agent host and SDK dependencies with Pontia. Node.js LTS remains required; select `claude-agent` during `pontia init` to check dependencies and enable the integration.
- Raised the minimum macOS version for Pontia's local control plane to 13.5.

### Fixed

- Show authentication and model-request failures while the Claude SDK retries, without reporting a false task result.

## [0.6.9] - 2026-10-31

### Added

- Added Claude Agent session control, streaming output, tool approvals, native history browsing, and resuming closed sessions. Requires a separately installed Claude Agent host.
- Added a quick installation command and Getting started guide on the Account page for users without registered devices.

### Changed

- Highlighted Pontia's open-source positioning on the homepage and moved the GitHub link from the header to the Hero section.

## [0.6.8] - 2026-10-27

### Added

- Added non-interactive remote device registration with `pontia remote enable --edge EDGE_ID --name NAME`.
- Added an initialization guide covering interactive and step-by-step setup.
- Published the documentation as Markdown with an `llms.txt` index.

### Changed

- Expanded `pontia` command help with descriptions, usage notes, examples, and documentation links.

## [0.6.7] - 2026-10-27

### Added

- Added live reasoning from Codex, ACP, and Pi sessions to Dashboard as Thinking steps.

### Changed

- Loaded remote access in the Public Dashboard as a separately deployed module.

### Fixed

- Refreshed Dashboard session views when updates arrive while a session is still loading.

## [0.6.6] - 2026-10-23

### Changed

- Moved Settings to the Dashboard sidebar footer.

### Fixed

- Disabled agent clients without persisted management records for new sessions, including after restoring inherited settings.
- Rejected reserved ACP agent IDs `.` and `..` during configuration and session selection.
- Kept streamed tool output inside its collapsible tool details in Dashboard.

## [0.6.5] - 2026-10-22

### Added

- Added live tool execution status, results, and output in Dashboard for Pi, native Codex, and ACP sessions.
- Added Agent Client management in Dashboard and the `pontia client` CLI, with persistent configuration overrides, enable/disable controls for new sessions, and restoration of inherited settings.

### Changed

- Made initialization enable successfully installed client integrations through the running service.
- Added integration maintenance during updates for clients explicitly enabled in persisted settings.

## [0.6.4] - 2026-10-20

### Added

- Added a Dashboard preview and integration progress indicator to the Cloud homepage.
- Added workspace filtering for recent sessions in the Dashboard sidebar.

### Fixed

- Hid the pinned sessions group when no sessions are pinned.

## [0.6.3] - 2026-10-19

### Added

- Added streaming and recovery of native Codex tool calls.
- Added session waiting-state reporting for ACP permission interactions.

### Fixed

- Made `pontia up` prepare persistent local authentication, verify Dashboard availability, and print an authenticated Dashboard URL.

## [0.6.2] - 2026-10-17

### Added

- Added a session waiting state for blocking interactions, including native Codex approval requests.

### Changed

- Standardized logo stripe spacing and used the full logo in Cloud pages and the Dashboard sidebar.
- Removed the Progress link from the Cloud site header.

### Fixed

- Preserved the device connection when navigating between Dashboard pages for the same device.

## [0.6.1] - 2026-10-17

### Changed

- Hid the Workflows entry from the Dashboard sidebar.

### Fixed

- Read offline Pi session entry history from persisted JSONL files.
- Improved logo rendering at small sizes and on dark backgrounds.

## [0.6.0] - 2026-10-17

### Added

- Added ACP agent integration with registry and local command launches, agent selection, permission requests, conversation history, and bound-session recovery.
- Added local ACP defaults for Grok Build, Kimi CLI, and OpenCode with per-agent configuration overrides.
- Added shared session interactions and Codex approval controls for commands, file changes, and additional permissions.
- Added a chat actions menu beside the session status in Dashboard.
- Added a client integration capability overview to the Cloud homepage.

### Changed

- Simplified SQLite validation by removing duplicate domain checks and defensive triggers.

### Fixed

- Made Pi turn-start reporting idempotent so retries do not create duplicate turns.
- Showed chat creation and interaction errors as transient toasts in Dashboard.
- Hid chat actions on the new chat page and adjusted agent state indicator colors.
- Declared explicit client control roles and replaced stale readiness metadata on reconnect.

## [0.5.3] - 2026-10-13

### Added

- Added context compaction controls, events, and history for Pi and Codex sessions.
- Added remote device status and profile management.
- Added hosted privacy and terms pages and expanded the public documentation.

### Changed

- Recorded authentication session activity and request details in Cloud.
- Simplified Cloud session and device revocation.

### Fixed

- Matched Dashboard tool results to calls by their stable identities.

## [0.5.2] - 2026-10-12

### Added

- Added Cloud controls for editing device names and handles.
- Added live Codex assistant output through the shared conversation streaming path.

### Changed

- Completed the Dashboard migration of profiles, workspaces, sessions, Inbox, timelines, and public device data to TanStack Query.
- Moved Pi entry history recovery to a bounded runtime RPC.
- Published installer scripts directly from the repository release workflow.

### Removed

- Removed the obsolete message update event and its volatile event broker path.

## [0.5.1] - 2026-10-10

### Added

- Added a unified Sessions view with active and archived tabs backed by a dedicated session overview query.
- Added the Edge initialization retry command to failed deployment instructions in Cloud.

### Changed

- Migrated Dashboard session, workspace, and workflow reads and invalidation to TanStack Query.
- Aligned the Dashboard settings navigation with Cloud.
- Unified macOS service executable discovery across supported installation locations.

### Fixed

- Preserved session activity timestamps when management metadata changes.

## [0.5.0] - 2026-10-10

### Added

- Added macOS support for running, installing, and updating the Pontia control plane.
- Added live health status to Edge deployment settings in Cloud.
- Added a sitemap for public Cloud pages.

### Changed

- Moved Agent Client setup, profiles, lifecycle handling, configuration, and Dashboard behavior behind client-owned contracts.
- Centralized Agent Client registration and background service startup.

### Fixed

- Showed total chat duration in completed work summaries.
- Limited queued-message displays to pending and failed Inbox messages.
- Restricted platform-specific service helpers to supported operating systems.
- Verified the local Edge process after updates before reporting success.

## [0.4.3] - 2026-10-09

### Added

- Added live and completed turn durations to Dashboard conversations.

### Changed

- Unified binaries, the Pi client, and Cloudflare applications under the root product version and a single production release workflow.

### Fixed

- Accepted URL-safe credential secrets containing underscores when Edge connects to Cloud.
- Hid injected Pi skill instructions from Dashboard conversation messages and generated session titles.
- Allowed managed Codex threads to receive their first input and recover before Codex materializes their rollout history.

## [0.4.2] - 2026-10-09

### Added

- Added Cloud settings for managing sign-in methods, registered devices, browser and CLI sessions, and Edge deployments.
- Added Cloud documentation for setup, remote access, and Pontia's architecture.
- Added resumable Edge initialization with `pontia-edge retry`.

### Changed

- Redesigned the Cloud landing page and added direct entry points to the Dashboard and documentation.
- Simplified `pontia init` by using the home directory for first-time workspace access and preserving existing roots without prompting.
- Reused Cloudflare build artifacts across deployment jobs and prerendered Cloud documentation routes.

### Fixed

- Made the Edge administration script directly executable.

## [0.4.1] - 2026-10-08

### Added

- Added automatic stable release updates for Edge deployments.
- Added explicit runtime lifecycle events and stable session runtime identities across Agent Client integrations.
- Restored native Codex thread integration and added managed Codex TUI runtime lifecycle support.

### Changed

- Consolidated Public Dashboard device connection bootstrap into a single capability exchange.
- Updated the Pi extension to use stable session runtimes.

### Fixed

- Closed Codex subscription lifecycle gaps during session and Workflow execution.
- Waited for workspace loading to settle before showing new-chat onboarding.

## [0.4.0] - 2026-10-06

### Added

- Added end-to-end encryption between the Public Dashboard and devices, backed by a shared native/WASM protocol implementation with authenticated session establishment, replay protection, and encrypted streaming responses.
- Added Cloud-issued short-lived E2E capabilities, proof-of-possession device registration, and persistent device encryption identities.
- Added `pontia remote rotate-key` for replacing a device encryption identity.

### Changed

- Routed local token-authenticated and remotely E2E-authenticated requests through the same External API router and shared 2 MiB request-body policy.
- Restricted Edge and device tunnels to the fixed encrypted session and request transports; Edge now relays ciphertext without interpreting Dashboard API traffic.
- Generated the Public Dashboard WASM module during Cloudflare deployment instead of storing generated bindings in Git.

### Fixed

- Enforced expiry when authenticating CLI credentials.
- Authenticated complete bounded E2E requests before dispatching them to business handlers or refreshing session activity.

### Removed

- Removed plaintext Dashboard access tickets, browser authorization cookies, Edge SQLite browser authorization state, and the trusted-tunnel authentication bypass.

## [0.3.6] - 2026-10-03

### Changed

- Used system-configured DNS servers for Edge certificate propagation checks instead of a fixed external DoH service.
- Bounded Edge DNS propagation waits to five minutes and reported progress every 15 seconds.
- Added explicit timeouts and progress reporting for Edge Cloud and ACME requests.

### Fixed

- Hardened Edge initialization cancellation with SIGINT/SIGTERM handlers installed before initialization and cancellable systemctl calls.
- Cleaned up shared HTTP-01 challenge tokens after certificate issuance timeouts.

## [0.3.5] - 2026-10-03

### Added

- Added `pontia-edge update` to install verified, signed stable releases.
- Added owned Edge listings and a deployment command page in Cloud.

### Changed

- Removed the explicit Let's Encrypt subscriber agreement flag from Edge initialization.

### Fixed

- Discovered Edge public IPv4 addresses through Cloud to support NAT deployments.
- Allowed localhost HTTP authentication in Cloud development environments.

## [0.3.4] - 2026-10-03

### Added

- Added `pontia update` to install verified, signed stable releases.
- Added signed release manifests and Linux installers distributed through R2.
- Added custom Edge ports and DNS-01 certificate issuance.
- Added guided remote-access setup during initialization and a command to disable remote access.

### Changed

- Updated the Pi client integration for Pi 1.0.
- Moved generated device names to private vocabulary tables.

### Fixed

- Kept active Cloud browser sessions signed in with sliding session refresh.

## [0.3.3] - 2026-10-01

### Added

- Added scheduled cleanup for expired Edge connection tickets and their DNS records.
- Added clearer progress reporting to the Edge deployment console.

### Fixed

- Stabilized Edge DNS configuration and improved Cloudflare API error handling.
- Allowed public Cloudflare API requests from Cloud and the cleanup worker.
- Accepted underscores in CLI login credentials.
- Fixed the Dashboard device bootstrap form flow.

## [0.3.2] - 2026-10-01

### Fixed

- Deferred self-hosted Edge registration until its public HTTPS health endpoint has been verified.
- Verified Edge public IPv4 control through direct HTTP probes without following redirects.

## [0.3.1] - 2026-09-30

### Fixed

- Built Linux release binaries on Ubuntu 22.04 to support systems with glibc 2.35 or newer, including Debian 12.

## [0.3.0] - 2026-09-30

### Added

- Added self-hosted Edge enrollment, authenticated device tunnels, one-time connection tickets, and automated Edge networking.
- Added Cloud account linking, device authorization, and remote Dashboard access through registered Edge devices.
- Added an experimental native Codex integration with conversation history, runtime control, model selection, profile binding, and daemon management.
- Added live turn output, richer tool-use rendering, file mentions, chat slash commands, and archived-session recovery to the Dashboard.

### Changed

- Moved Agent Client integrations behind dedicated adapters and application services, with Pi control and event reporting using bidirectional Unix JSON-RPC.
- Redesigned the Dashboard and split local and public operating modes behind explicit build boundaries.
- Renamed the hosted website domain to Cloud and migrated its package tooling to Bun.
- Unified business HTTP endpoints under `/api/v1` and simplified native session control and history recovery.

### Fixed

- Added durable Workflow retries when Pi nodes fail to launch or report their initial turn.
- Improved Pi and Codex reconnection, native history recovery, turn-boundary restoration, and Inbox delivery retry handling.
- Hardened Cloud and Edge authorization, device login, deployment configuration, and tunnel authentication.

## [0.2.1] - 2026-09-11

### Added

- Added an Active Workspaces dialog to the Dashboard.

### Changed

- Redesigned Workflow history around direct revision selection, per-phase historical views, and replanning records grouped by revision.
- Simplified Workflow file handoffs by giving agents exact input, output, and problem-report paths and removing file arguments from submission and patch commands.
- Clarified Workflow worker completion and replanning instructions.
- Simplified the product and Pi plugin setup documentation.
- Automated Pi plugin releases through npm Trusted Publishing.

### Fixed

- Bounded persisted turn input summaries to prevent large Workflow prompts from exceeding event payload limits.
- Made turn-start reporting failures fail affected Workflows instead of leaving submitted nodes waiting indefinitely.

## [0.2.0] - 2026-09-09

### Added

- Added Workflow pause/resume controls, recoverable coordination, and definition revision history.
- Added Workflow patch requests, replanner sessions, patch application/rejection, and side-effect recovery.
- Added Dashboard views for Workflow revisions, patch timelines, and replanning history.
- Added guided workspace setup, improved directory browsing, and a queued messages panel.

### Changed

- Local setup now installs the local Pi plugin, and `pontia up` restarts an already-running service.

### Fixed

- Improved Workflow turn correlation and monitor wait stability.
- Fixed Pi interruption reporting and excluded ephemeral and headless sessions from tracking.
- Fixed initialization bind address defaults, service startup failure handling, and runtime binding migration preservation.

### Removed

- Removed the obsolete Claude Code integration; Pi remains the supported agent client.

## [0.1.0] - 2026-08-20

Pontia's first public preview establishes a local control plane for long-lived coding-agent sessions.

### Added

- Added the `pontia` lifecycle CLI and `pontiad` Control Plane daemon, with interactive setup and per-user service management on Linux and macOS.
- Added the first-party Pi integration for controlling real, tmux-backed TUI sessions from either the terminal or Web Dashboard.
- Added Dashboard support for creating, viewing, resuming, interrupting, and terminating sessions across configured workspaces.
- Added native conversation history, branching and replay, queued messages, context usage, file mentions, and Git status visibility.
- Added experimental linear Workflow execution through the CLI and Dashboard.

### Known limitations

- Pontia is experimental and currently supports Pi as its only active agent-client integration.
- Agent-planned WorkItem DAG orchestration is not included in this release.

[0.12.7]: https://github.com/anthod0/pontia/compare/v0.12.6...v0.12.7
[0.12.6]: https://github.com/anthod0/pontia/compare/v0.12.5...v0.12.6
[0.12.5]: https://github.com/anthod0/pontia/compare/v0.12.4...v0.12.5
[0.12.4]: https://github.com/anthod0/pontia/compare/v0.12.3...v0.12.4
[0.12.3]: https://github.com/anthod0/pontia/compare/v0.12.2...v0.12.3
[0.12.2]: https://github.com/anthod0/pontia/compare/v0.12.1...v0.12.2
[0.12.1]: https://github.com/anthod0/pontia/compare/v0.12.0...v0.12.1
[0.12.0]: https://github.com/anthod0/pontia/compare/v0.11.27...v0.12.0
[0.11.27]: https://github.com/anthod0/pontia/compare/v0.11.26...v0.11.27
[0.11.26]: https://github.com/anthod0/pontia/compare/v0.11.25...v0.11.26
[0.11.25]: https://github.com/anthod0/pontia/compare/v0.11.24...v0.11.25
[0.11.24]: https://github.com/anthod0/pontia/compare/v0.11.23...v0.11.24
[0.11.23]: https://github.com/anthod0/pontia/compare/v0.11.22...v0.11.23
[0.11.22]: https://github.com/anthod0/pontia/compare/v0.11.21...v0.11.22
[0.11.21]: https://github.com/anthod0/pontia/compare/v0.11.20...v0.11.21
[0.11.20]: https://github.com/anthod0/pontia/compare/v0.11.19...v0.11.20
[0.11.19]: https://github.com/anthod0/pontia/compare/v0.11.18...v0.11.19
[0.11.18]: https://github.com/anthod0/pontia/compare/v0.11.17...v0.11.18
[0.11.17]: https://github.com/anthod0/pontia/compare/v0.11.16...v0.11.17
[0.11.16]: https://github.com/anthod0/pontia/compare/v0.11.15...v0.11.16
[0.11.15]: https://github.com/anthod0/pontia/compare/v0.11.14...v0.11.15
[0.11.14]: https://github.com/anthod0/pontia/compare/v0.11.13...v0.11.14
[0.11.13]: https://github.com/anthod0/pontia/compare/v0.11.12...v0.11.13
[0.11.12]: https://github.com/anthod0/pontia/compare/v0.11.11...v0.11.12
[0.11.11]: https://github.com/anthod0/pontia/compare/v0.11.10...v0.11.11
[0.11.10]: https://github.com/anthod0/pontia/compare/v0.11.9...v0.11.10
[0.11.9]: https://github.com/anthod0/pontia/compare/v0.11.8...v0.11.9
[0.11.8]: https://github.com/anthod0/pontia/compare/v0.11.7...v0.11.8
[0.11.7]: https://github.com/anthod0/pontia/compare/v0.11.6...v0.11.7
[0.11.6]: https://github.com/anthod0/pontia/compare/v0.11.5...v0.11.6
[0.11.5]: https://github.com/anthod0/pontia/compare/v0.11.4...v0.11.5
[0.11.4]: https://github.com/anthod0/pontia/compare/v0.11.3...v0.11.4
[0.11.3]: https://github.com/anthod0/pontia/compare/v0.11.2...v0.11.3
[0.11.2]: https://github.com/anthod0/pontia/compare/v0.11.1...v0.11.2
[0.11.1]: https://github.com/anthod0/pontia/compare/v0.11.0...v0.11.1
[0.11.0]: https://github.com/anthod0/pontia/compare/v0.10.5...v0.11.0
[0.10.5]: https://github.com/anthod0/pontia/compare/v0.10.4...v0.10.5
[0.10.4]: https://github.com/anthod0/pontia/compare/v0.10.3...v0.10.4
[0.10.3]: https://github.com/anthod0/pontia/compare/v0.10.2...v0.10.3
[0.10.2]: https://github.com/anthod0/pontia/compare/v0.10.1...v0.10.2
[0.10.1]: https://github.com/anthod0/pontia/compare/v0.10.0...v0.10.1
[0.10.0]: https://github.com/anthod0/pontia/compare/v0.9.11...v0.10.0
[0.9.11]: https://github.com/anthod0/pontia/compare/v0.9.10...v0.9.11
[0.9.10]: https://github.com/anthod0/pontia/compare/v0.9.9...v0.9.10
[0.9.9]: https://github.com/anthod0/pontia/compare/v0.9.8...v0.9.9
[0.9.8]: https://github.com/anthod0/pontia/compare/v0.9.7...v0.9.8
[0.9.7]: https://github.com/anthod0/pontia/compare/v0.9.6...v0.9.7
[0.9.6]: https://github.com/anthod0/pontia/compare/v0.9.5...v0.9.6
[0.9.5]: https://github.com/anthod0/pontia/compare/v0.9.4...v0.9.5
[0.9.4]: https://github.com/anthod0/pontia/compare/v0.9.3...v0.9.4
[0.9.3]: https://github.com/anthod0/pontia/compare/v0.9.2...v0.9.3
[0.9.2]: https://github.com/anthod0/pontia/compare/v0.9.1...v0.9.2
[0.9.1]: https://github.com/anthod0/pontia/compare/v0.9.0...v0.9.1
[0.9.0]: https://github.com/anthod0/pontia/compare/v0.8.16...v0.9.0
[0.8.16]: https://github.com/anthod0/pontia/compare/v0.8.15...v0.8.16
[0.8.14]: https://github.com/anthod0/pontia/compare/v0.8.13...v0.8.14
[0.8.13]: https://github.com/anthod0/pontia/compare/v0.8.12...v0.8.13
[0.8.12]: https://github.com/anthod0/pontia/compare/v0.8.11...v0.8.12
[0.6.9]: https://github.com/anthod0/pontia/compare/v0.6.8...v0.6.9
[0.6.8]: https://github.com/anthod0/pontia/compare/v0.6.7...v0.6.8
[0.6.7]: https://github.com/anthod0/pontia/compare/v0.6.6...v0.6.7
[0.6.6]: https://github.com/anthod0/pontia/compare/v0.6.5...v0.6.6
[0.6.5]: https://github.com/anthod0/pontia/compare/v0.6.4...v0.6.5
[0.4.0]: https://github.com/anthod0/pontia/compare/v0.3.6...v0.4.0
[0.3.6]: https://github.com/anthod0/pontia/compare/v0.3.5...v0.3.6
[0.3.5]: https://github.com/anthod0/pontia/compare/v0.3.4...v0.3.5
[0.3.4]: https://github.com/anthod0/pontia/compare/v0.3.3...v0.3.4
[0.3.3]: https://github.com/anthod0/pontia/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/anthod0/pontia/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/anthod0/pontia/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/anthod0/pontia/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/anthod0/pontia/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/anthod0/pontia/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/anthod0/pontia/releases/tag/v0.1.0
