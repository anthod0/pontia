<div align="center">
  <img src="assets/brand/logo-idle.svg" width="64" alt="Pontia">
  <h1>Pontia</h1>
</div>

Pontia（桥）在你的本机常驻运行一个或多个 Bot，让你从电脑或手机浏览器委派和协调编程任务。无需同时紧盯大量终端标签页与工作树，也不必把并行任务全挤进同一个聊天框：交给本机 Bot 在后台调度多个并行 Helper，用话题隔离各自上下文，再通过消息面板异步处理待办与决策。

🌐 [主页](https://pontia.dev/zh) · ▶️ [在线演示](https://pontia.dev/zh) · 🖥️ [控制台](https://app.pontia.dev) · 📖 [文档](https://pontia.dev/zh/docs) · 🌍 [English](README.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://files.pontia.dev/cloud/hero-window-dark-4751a33b9b34.png">
  <img src="https://files.pontia.dev/cloud/hero-window-light-8788f35a3a21.png" alt="Juniper 汇报野外指南的发布进展，右侧待办面板列出两个待确认的问题">
</picture>

## 复用现有订阅

Pontia 直接在本机运行受支持的官方 CLI 与 Claude Agent SDK，复用你已有的订阅、API Key 或自定义端点，凭据始终留在本地设备。

## 主要功能

- **多 Bot 与并行 Helper**：在同一台设备上运行一个或多个常驻 Bot 分别负责不同方向，每个 Bot 在后台调度多个并行 Helper 推进子任务。
- **话题**：将并行任务拆入独立话题，各任务的对话上下文、关联文件与 Helper 进展彼此隔离，保持主对话清晰。
- **消息面板（待办与收藏）**：异步处理决策与信息沉淀——Bot 会把需要确认的问题与审批放进待办列表，你也可以收藏关键回复与结果以便随时查阅。
- **团队频道**：支持共享频道、论坛话题与私信协作；在对话中 `@` 队友的 Bot 即可发起委派，经设备主人审核确认后在其本机执行并返回结果。
- **原生会话介入与本地预览**：随时打开任一 Helper 正在运行的原生 CLI 会话查看细节或直接接管，并在对话侧栏预览本机文件、HTML 原型、本地开发服务与 Git 变更。
- **工作流与定时任务**：编排带依赖关系与并行节点的多阶段工作流，或配置按计划自动运行的定时任务，由设备按期执行会话或工作流并向对应 Bot 汇报结果。
- **角色配置与跨会话共享记忆**：通过角色配置为不同分工选定合适的 CLI、模型与系统指令；同一台设备上的所有 Bot 共用跨会话记忆，并遵循你保存在 `USER.md` 中的个人偏好。
- **端到端加密设备直连**：通过公共或自托管 Edge，在电脑或手机浏览器中以端到端加密方式直连你名下的任一已注册设备。

## 支持的客户端

- **Claude Code**
- **Codex**
- **OpenCode**
- **Grok Build**
- **Kiro**
- **Google Antigravity**
- **Pi**

配置方法见[客户端配置指南](https://pontia.dev/zh/docs/agent-clients)。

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

想先体验界面？直接打开[在线演示](https://pontia.dev/zh)。

## 界面截图

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>TODO</strong><br>
      查看并回复 Bot 提出的问题。<br><br>
      <img src="https://files.pontia.dev/cloud/sidebar-todo-1120-ebb71a079b53.webp" alt="TODO 侧栏中来自 Juniper 的两个问题">
    </td>
    <td width="50%" valign="top">
      <strong>Context</strong><br>
      查看一项决定的来龙去脉。<br><br>
      <img src="https://files.pontia.dev/cloud/sidebar-context-1120-ceb96e279035.webp" alt="最初的路线问题、调查结果，以及当前选中的命名决策">
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>Preview</strong><br>
      在聊天侧栏打开本地开发服务。<br><br>
      <img src="https://files.pontia.dev/cloud/sidebar-preview-1120-6a627b49a1f9.webp" alt="本地运行的 Luma 指南展示 Cedar Spur 路线">
    </td>
    <td width="50%" valign="top">
      <strong>工作流</strong><br>
      查看工作流中并行任务的进度和依赖关系。<br><br>
      <img src="https://files.pontia.dev/cloud/sidebar-workflow-1120-c73d6cee1fe5.webp" alt="包含 14 个节点的 Cowork 工作流，3 个任务已完成，3 个正在运行">
    </td>
  </tr>
</table>

## 文档

[安装指南](https://pontia.dev/zh/docs/getting-started) · [CLI 命令参考](https://pontia.dev/zh/docs/cli) · [安全模型](https://pontia.dev/zh/docs/security) · [自托管 Edge](https://pontia.dev/zh/docs/self-hosted-edge)

## 许可证

[Apache License 2.0](LICENSE)
