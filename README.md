<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="public/brand/flowstrap-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="public/brand/flowstrap-light.svg" />
    <img src="public/brand/flowstrap-dark.svg" alt="Flowstrap" width="88" height="88" />
  </picture>

  <h1>Flowstrap</h1>
  <p>用 Tauri 2 + Material 3 Expressive 写的 Windows Roblox 启动器。</p>
</div>

## 主要功能

- **启动与维护**：管理 Roblox Player / Studio 安装、更新与自动修复，下载前校验签名和哈希，支持 Place ID 启动与实验性多开。
- **FastFlags / 字体 / Mods**：支持 Player & Studio 独立 FastFlags、免安装替换游戏内字体（内置 Inter / Noto Sans SC / JetBrains Mono，也可导自定义字体）和 Mods 资源包，改坏了随时还原。
- **游戏内叠加层 & 灵动岛**：按 `Alt + F` 呼出控制面板，支持九宫格调位置、单独调 Roblox 音量、一键重连原房，顶部带 M3E 灵动岛提示。
- **即时回放与录屏**：进游戏默认内存缓冲最近 30 秒，按 `Alt + Shift + S` 直接保存 MP4 到 `视频\Flowstrap`，也可在菜单里手动持续录屏。
- **B 站直播联动（RB-Linker）**：扫码登录 B 站后监听 `#好友 用户名/ID` 弹幕自动发 Roblox 好友申请，支持可选自动同意；凭据用本机 Windows DPAPI 加密保存。
- **其他**：本地日志活动追踪、最近游玩封面、Discord Rich Presence、缓存一键清理。

## 快捷键

| 按键 | 作用 |
| :--- | :--- |
| `Alt + F` | 打开 / 关闭游戏内叠加层（冲突时自动回退 `Alt + Shift + F`，设置里可改） |
| `Alt + Shift + S` | 保存最近 30 秒即时回放 |
| `Esc` | 关闭叠加层回到游戏 |

## 回放前置条件

- Windows Build `20348` 及以上，带硬件编码驱动（NVENC / AMF / QSV）。
- 程序不捆绑也不自动下载 FFmpeg，把支持 `gfxcapture` 的 `ffmpeg.exe` 放到 `flowstrap.exe` 同目录或 `%ProgramFiles%\ffmpeg\bin` 即可。

## 本地构建

环境需要 Node.js、Rust `1.88+`、Windows C++ 构建工具和 WebView2：

```powershell
npm ci
npm run tauri:dev    # 开发运行
npm run tauri:build  # 打包 NSIS 安装包
```

> 仅看前端页面可以跑 `npm run dev`；Rust 不在默认路径时把 `FLOWSTRAP_RUST_BIN` 指向 `bin` 目录就行。

## 许可说明

- 内置 `src-tauri/rb-linker-rs` 遵循 **PolyForm Noncommercial 1.0.0**（见 [LICENSE](src-tauri/rb-linker-rs/LICENSE)）— `Copyright (c) 2026 RB-Linker contributors`。
- `public/fonts/` 下的内置字体遵循各自的 SIL OFL 授权。
