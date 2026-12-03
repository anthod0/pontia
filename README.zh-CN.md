<div align="center">
  <img src="assets/brand/logo-idle.svg" width="64" alt="Pontia">
  <h1>Pontia</h1>
</div>

Pontia（桥）让你从电脑或手机浏览器给 Lead Bot 派任务，由它协调开发机上的编程助手一起完成。

🌐 [主页](https://pontia.dev) · 🖥️ [Dashboard](https://app.pontia.dev) · 🌍 [English](README.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://files.pontia.dev/cloud/hero-window-dark-676bf36f6898.png">
  <img src="https://files.pontia.dev/cloud/hero-window-light-25250a18ba8f.png" alt="Lead Bot 向 12 名 Helper 分派任务，对话右侧显示设置页预览">
</picture>

## 复用现有订阅（BYOS）

Pontia 直接在本机运行受支持的官方 CLI 和 Claude Agent SDK，复用你已有的订阅、API Key 或自定义端点，不提取或转发 OAuth Token。

## 主要功能

- **需要的时候才提醒你**：Lead Bot 只把需要你决定或确认的事项放进待办。
- **随时介入原生会话**：打开任一 Helper 正在运行的原生 CLI 会话，查看进展或直接接管。
- **轻松访问本机**：在电脑或手机浏览器中安全预览本机文件、HTML 原型和 localhost 开发服务。
- **使用最合适的模型**：通过 Agent Profile 为每个角色选择合适的模型，并从七种受支持的 CLI 中选用一种。
- **记住你的事情**：同一台设备上的 Bot 能跨会话回顾以往的决定，并遵循你写在 `USER.md` 里的偏好。
- **每台设备都能加密直连**：无论身在何处，都能从浏览器通过端到端加密连接直达任一已注册的开发机。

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

1. 准备一台启用了 systemd 用户服务的 Linux 机器，或一台运行 macOS 13.5 及以上版本的 Mac。安装 Node.js LTS、npm 和要使用的编程 CLI。
2. 在这台机器上运行以下命令，按提示登录 Pontia 并注册设备。

   ```sh
   npx @pontia/cli init
   ```

3. 打开[控制台](https://app.pontia.dev)，选中刚注册的设备，给 Lead Bot 派发第一个任务。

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
