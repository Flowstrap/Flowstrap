<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/hero-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/hero-light.svg" />
    <img src="docs/assets/readme/hero-dark.svg" width="100%" alt="Flowstrap Windows 桌面端 Roblox 启动器" />
  </picture>

  <p>
    <a href="https://flowstrap.app">官方网站</a> ·
    <a href="https://github.com/Flowstrap/Flowstrap/releases">下载安装包</a> ·
    <a href="docs/GUIDE.md">详细文档与构建指南</a> ·
    <a href="installer/README.md">安装与卸载向导</a> ·
    <a href="https://qm.qq.com/q/bBTqDm2XL2">官方 QQ 群</a> ·
    <a href="https://github.com/Flowstrap/Flowstrap/discussions">社区讨论</a> ·
    <a href="https://github.com/Flowstrap/Flowstrap/issues">问题反馈</a>
  </p>
</div>

> [!NOTE]
> Flowstrap 是由 Flowstrap 社区开发的开源 Windows Roblox 启动器，主打 Material 3 Expressive 视觉与交互体验。项目随缘更新，不保证稳定，大部分功能可能长期处于实验性状态。
>
> 有想要的新功能可以去 [Discussions](https://github.com/Flowstrap/Flowstrap/discussions) 或 [官方 QQ 群](https://qm.qq.com/q/bBTqDm2XL2) 聊聊，也欢迎直接提 [Issue](https://github.com/Flowstrap/Flowstrap/issues) 或 [PR](https://github.com/Flowstrap/Flowstrap/pulls)。

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/bento-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/bento-light.svg" />
    <img src="docs/assets/readme/bento-dark.svg" width="100%" alt="Flowstrap 核心功能" />
  </picture>
</div>

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/shortcuts-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/shortcuts-light.svg" />
    <img src="docs/assets/readme/shortcuts-dark.svg" width="100%" alt="Flowstrap 常用快捷键" />
  </picture>
</div>

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/release-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/release-light.svg" />
    <img src="docs/assets/readme/release-dark.svg" width="100%" alt="Flowstrap 版本与更新频道" />
  </picture>
</div>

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
