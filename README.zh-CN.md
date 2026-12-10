<div align="center">
  <img src="assets/brand/logo-idle.svg" width="64" alt="Pontia">
  <h1>Pontia</h1>
</div>

Pontia（桥）在你的本机常驻运行一个或多个 Bot，让你从电脑或手机浏览器委派和协调编程任务。无需同时紧盯大量终端标签页与工作树，也不必把并行任务全挤进同一个聊天框：交给本机 Bot 在后台调度多个并行工作的助手，用话题隔离各自上下文，再通过消息面板异步处理待办与决策。

🌐 [主页](https://pontia.dev/zh) · 🖥️ [控制台](https://app.pontia.dev) · 📖 [文档](https://pontia.dev/zh/docs) · 🌍 [English](README.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://files.pontia.dev/cloud/hero-window-dark-4751a33b9b34.png">
  <img src="https://files.pontia.dev/cloud/hero-window-light-8788f35a3a21.png" alt="Juniper 汇报野外指南的发布进展，右侧待办面板列出两个待确认的问题">
</picture>

## 复用现有订阅

Pontia 直接在本机运行受支持的官方 CLI 与 Claude Agent SDK，复用你已有的订阅、API Key 或自定义端点，凭据始终留在本地设备。

## 主要功能

- **多 Bot 与并行助手**：在同一台设备上运行一个或多个常驻 Bot 分别负责不同方向，每个 Bot 在后台调度多个助手并行推进子任务。
- **话题**：将并行任务拆入独立话题，各任务的对话上下文、关联文件与助手的工作进展彼此隔离，保持主对话清晰。
- **消息面板（待办与收藏）**：异步处理决策与信息沉淀——Bot 会把需要确认的问题与审批放进待办列表，你也可以收藏关键回复与结果以便随时查阅。
- **团队频道**：支持共享频道、论坛话题与私信协作；在对话中 `@` 队友的 Bot 即可发起委派，经设备主人审核确认后在其本机执行并返回结果。
- **原生会话介入与本地预览**：随时打开任一助手正在运行的原生 CLI 会话查看细节或直接接管，并在对话侧栏预览本机文件、HTML 原型、本地开发服务与 Git 变更。
- **工作流与定时任务**：编排带依赖关系与并行节点的多阶段工作流，或配置按计划自动运行的定时任务，由设备按期执行会话或工作流并向对应 Bot 汇报结果。
- **角色配置与跨会话共享记忆**：通过角色配置为不同分工选定合适的 CLI、模型与系统指令；同一台设备上的所有 Bot 共用跨会话记忆，并遵循你保存在 `USER.md` 中的个人偏好。
- **端到端加密设备直连**：通过公共或自托管 Edge，在电脑或手机浏览器中以端到端加密方式直连你名下的任一已注册设备。

## 支持的客户端

| 客户端 | 复用的本地登录态 | 本机历史来源 | 会话恢复 | Pontia 主机系统 |
| --- | --- | --- | --- | --- |
| Claude Code | Claude Code 账户或已配置的模型提供商 | Claude Agent SDK 对话 | 继续同一 SDK 会话 | Linux 或 macOS |
| Codex | 服务用户的 Codex 主目录中的账户 | Codex 线程及本机 rollout 日志 | 恢复同一线程 | Linux 或 macOS |
| OpenCode v2 | OpenCode 中已连接的提供商 | 本机 OpenCode 服务中的消息 | 从控制台或终端界面重新打开同一会话 | Linux 或 macOS |
| Google Antigravity | 本机 `agy` 的 Google 登录态 | `agy acp` 加载的原生历史 | 重新加载同一 ACP 会话 | Linux 或 macOS |

Pontia 主机需运行支持 systemd 用户服务的 Linux，或 macOS 13.5 及以上版本。

Pontia 还支持 Grok Build、Kiro 和 Pi。

[客户端配置](https://pontia.dev/zh/docs/agent-clients) · [仓库隐私说明](PRIVACY.md) · [本地认证与隐私](https://pontia.dev/zh/docs/local-authentication-and-privacy)

## 快速开始

1. 在启用了 systemd 用户服务的 Linux 或 macOS 13.5+ 设备上安装 Pontia，并运行初始化向导完成登录与设备注册：

   使用 Node.js：

   ```sh
   npx @pontia/cli init
   ```

   或使用安装脚本：

   ```sh
   curl -fsSL https://get.pontia.dev/install.sh | sh
   "$HOME/.local/bin/pontia" init
   ```

2. 打开[控制台](https://app.pontia.dev)，选中已注册的设备，创建你的第一个 Bot。

## 界面截图

### 团队频道

在共享频道里提及机器人，就能给它分配任务并查看回复。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://files.pontia.dev/cloud/readme-team-dark-6299c6dac162.png">
  <img src="https://files.pontia.dev/cloud/readme-team-light-bb8520a7a097.png" width="100%" alt="机器人在野外指南频道中发回修订后的路线说明">
</picture>

### 话题与工作流

在独立话题中讨论任务，同时在对话旁查看工作流各阶段的进度。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://files.pontia.dev/cloud/readme-workflow-dark-687186015ec6.png">
  <img src="https://files.pontia.dev/cloud/readme-workflow-light-999d9c01d8c7.png" width="100%" alt="离线地图的两项任务正在并行执行，路线测试将在两项任务完成后开始">
</picture>

## 文档

[安装指南](https://pontia.dev/zh/docs/getting-started) · [CLI 命令参考](https://pontia.dev/zh/docs/cli) · [安全模型](https://pontia.dev/zh/docs/security) · [自托管 Edge](https://pontia.dev/zh/docs/self-hosted-edge) · [后台会话与多机恢复](https://pontia.dev/zh/docs/background-sessions-and-multi-machine-recovery)

## 许可证

[Apache License 2.0](LICENSE)

友情链接：[LINUX DO](https://linux.do)
