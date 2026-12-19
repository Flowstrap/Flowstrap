<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="public/brand/flowstrap-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="public/brand/flowstrap-light.svg" />
    <img src="public/brand/flowstrap-dark.svg" alt="Flowstrap Logo" width="104" height="104" />
  </picture>

  <h1>Flowstrap</h1>

  <p>面向 Windows 的现代 Roblox 启动器与游戏内伴侣 · Tauri 2 + Material 3 Expressive</p>

  <p>
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-00687b?style=for-the-badge&logo=windows&logoColor=white" alt="Windows" />
    <img src="https://img.shields.io/badge/Tauri-2.x-5cd5ee?style=for-the-badge&logo=tauri&logoColor=003640" alt="Tauri 2" />
    <img src="https://img.shields.io/badge/Rust-1.88%2B-004e5d?style=for-the-badge&logo=rust&logoColor=b5ebff" alt="Rust 1.88+" />
    <img src="https://img.shields.io/badge/UI-Material%203%20Expressive-25b8d9?style=for-the-badge&logo=materialdesign&logoColor=003640" alt="M3E" />
  </p>

  <p>
    <a href="docs/GUIDE.md">详细文档与构建指南</a> ·
    <a href="installer/README.md">安装与卸载向导</a> ·
    <a href="src-tauri/rb-linker-rs/LICENSE">RB-Linker 许可</a>
  </p>
</div>

---

> [!NOTE]
> 本启动器纯属开发者个人审美的产物，初衷只是想做一款 Material 3 Expressive 风格的 Roblox 启动器。项目不保证稳定或定期更新，大多数功能也可能长期处于实验性状态。如果你有想要的新功能，欢迎到 [GitHub Discussions](https://github.com/Flowstrap/Flowstrap/discussions) 交流（会定期查看并收录），也可以直接提交 [Issue](https://github.com/Flowstrap/Flowstrap/issues) 或 [Pull Request](https://github.com/Flowstrap/Flowstrap/pulls)。

## 概览

- **启动与更新**：独立管理 Roblox Player / Studio，支持 Place ID 启动与实验性多开。点击「检查并更新 Player」即可安装、更新或修复所选渠道的 Player，不启动游戏。「启动前检查更新」只影响启动时的行为。
- **启动器自动更新**：安装版打开时自动检查 GitHub Releases，后台下载并校验安装包，退出时静默安装。也可在「渠道与缓存」中立即重启更新。安装包还没上传时会自动重试。
- **FastFlags / 字体 / Mods**：支持独立 FastFlags、免安装换字体与 Mods 导入，随时可还原。
- **游戏内叠加层**：按 `Alt + F` 查看房间信息、截图、控制音量和录制，公开服可重连或重新匹配。状态胶囊可自选显示项，灵动岛提示进服、媒体保存和好友申请等事件。
- **即时回放 & 录屏**：默认自动缓冲最近 30 秒（`Alt + Shift + S` 保存）并支持手动持续录屏（安装包已内置 FFmpeg，开箱即用）。
- **B 站直播联动 & 集成**：内置加密存储的 RB-Linker 弹幕加好友助手，另带活动追踪、Discord RPC 与缓存清理。

状态胶囊的 FPS 来自 Windows 的 Player 画面提交统计或游戏日志，不使用帧率上限。Ping 需要开启「活动追踪」来确认当前房间。日志没有 Ping 时，Flowstrap 仅在游戏前台向已确认的游戏服务器发送低频 ICMP 回显请求。这个往返时间可能与游戏内延迟不同。无法采样时对应项会隐藏，不会要求管理员权限。

## 快捷键

| 按键 | 功能 |
| :--- | :--- |
| `Alt + F` | 打开 / 关闭游戏内叠加层（冲突时回退 `Alt + Shift + F`，可自定义） |
| `Alt + Shift + S` | 保存最近 30 秒即时回放 |
| `Esc` | 关闭叠加层回到游戏 |

## 快速构建

安装 Node.js、Rust `1.88+`、Windows C++ 构建工具与 WebView2 后执行：

```powershell
npm ci
npm run tauri:dev    # 开发运行
npm run tauri:build  # 打包 NSIS 安装包
```

> FFmpeg 回放配置、RB-Linker 细则、本地数据目录与自动化测试命令均已整理到 **[docs/GUIDE.md](docs/GUIDE.md)**。

## 许可

- 内置 `src-tauri/rb-linker-rs` 遵循 **PolyForm Noncommercial 1.0.0**（[LICENSE](src-tauri/rb-linker-rs/LICENSE)）— `Copyright (c) 2026 RB-Linker contributors`。
- `public/fonts/` 内置字体（Inter / Noto Sans SC / JetBrains Mono）遵循各自目录中的 SIL OFL 授权。
- Windows 安装包内置的 `ffmpeg.exe` 采用 **FFmpeg-Builds LGPL** 构建，遵循 **GNU LGPL v2.1+**（安装后位于 `licenses/ffmpeg.txt`）。
