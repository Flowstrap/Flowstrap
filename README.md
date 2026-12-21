<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="public/brand/flowstrap-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="public/brand/flowstrap-light.svg" />
    <img src="public/brand/flowstrap-dark.svg" alt="Flowstrap Logo" width="104" height="104" />
  </picture>

  <h1>Flowstrap</h1>

  <p>Windows 下的 Material 3 Expressive 风格 Roblox 启动器 · Tauri 2</p>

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
> 这个启动器纯属个人审美的产物，当初做它只是想要一款 Material 3 Expressive 风格的 Roblox 启动器。随缘更新，不保证稳定，大部分功能可能长期都处于实验性状态。
>
> 有想要的新功能可以去 [Discussions](https://github.com/Flowstrap/Flowstrap/discussions) 聊聊（看到合适的会收进来），也欢迎直接提 [Issue](https://github.com/Flowstrap/Flowstrap/issues) 或 [PR](https://github.com/Flowstrap/Flowstrap/pulls)。

## 主要功能

- **启动与版本**：支持 Roblox Player / Studio 管理、Place ID 直连、渠道切换、历史版本下载与实验性多开。
- **自定义**：支持 FastFlags 编辑、免安装换字体和本地 Mods 导入。可浏览社区清单、一键安装、检查更新，停用后下次启动还原。
- **游戏内叠加层**：按 `Alt + F` 呼出，可查看当前房间信息、重连或换服、截图和调音量，带状态胶囊与灵动岛提示。
- **回放与录屏**：支持 30 秒即时回放（`Alt + Shift + S` 保存）和手动录屏，安装包已自带 FFmpeg。
- **其他集成**：内置 RB-Linker（B 站弹幕加好友）、活动追踪、Discord RPC、缓存清理和自动更新。

## 快捷键

| 按键 | 功能 |
| :--- | :--- |
| `Alt + F` | 打开 / 关闭游戏内叠加层 |
| `Alt + Shift + S` | 保存最近 30 秒即时回放 |
| `Alt + J` | 开播后打开 / 收起弹幕回复 |
| `Esc` | 收起弹幕回复或关闭控制面板 |

## 本地构建

安装 Node.js、Rust `1.88+`、Windows C++ 构建工具和 WebView2 后执行：

```powershell
npm ci
npm run tauri:dev    # 开发运行
npm run tauri:build  # 打包 NSIS 安装包
```

更多配置说明、数据目录与测试命令见 **[docs/GUIDE.md](docs/GUIDE.md)**。

## 许可

- 本项目主体遵循 **GNU GPL v3.0** 协议（[LICENSE](LICENSE)）。
- `src-tauri/rb-linker-rs` 同样遵循 **GNU GPL v3.0** 协议（[LICENSE](src-tauri/rb-linker-rs/LICENSE)）。
- `public/fonts/` 内置字体（Inter / Noto Sans SC / JetBrains Mono）遵循各自目录中的 SIL OFL 授权。
- Windows 安装包内置的 `ffmpeg.exe` 采用 **FFmpeg-Builds LGPL** 构建，遵循 **GNU LGPL v2.1+**（安装后位于 `licenses/ffmpeg.txt`）。
