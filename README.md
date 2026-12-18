<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="public/brand/flowstrap-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="public/brand/flowstrap-light.svg" />
    <img src="public/brand/flowstrap-dark.svg" alt="Flowstrap Logo" width="96" height="96" />
  </picture>

  <h1>Flowstrap</h1>

  <p>
    <strong>面向 Windows 的现代 Roblox Player / Studio 启动器与游戏内伴侣</strong><br />
    基于 Tauri 2 + Rust 原生后端与 Material 3 Expressive 界面构建，集客户端校验修复、游戏内叠加层、顶部灵动岛、硬件即时回放与 B 站直播好友联动于一体。
  </p>

  <p>
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-00687b?style=flat-square&logo=windows" alt="Windows" />
    <img src="https://img.shields.io/badge/Tauri-2.x-5cd5ee?style=flat-square&logo=tauri&logoColor=003640" alt="Tauri 2" />
    <img src="https://img.shields.io/badge/Rust-1.88%2B-004e5d?style=flat-square&logo=rust&logoColor=b5ebff" alt="Rust 1.88+" />
    <img src="https://img.shields.io/badge/UI-Material%203%20Expressive-25b8d9?style=flat-square" alt="M3E" />
  </p>
</div>

---

## 核心功能

- **安全的客户端安装与自动修复**：独立管理 Roblox Player 与 Studio 安装目录，启动前校验下载清单、文件大小、MD5 与 Roblox Corporation Authenticode 签名；缺文件、签名失效或启动异常时自动修复并重试（启动准备阶段支持随时取消并清理临时文件）。
- **Material 3 Expressive 桌面界面**：基于 `@m3e/web` 与莫奈动态取色构建，支持亮/暗色主题切换、渠道管理、引擎预设、Place ID 直连启动及实验性多开。
- **原生游戏内叠加层与 M3E 灵动岛**：按热键即时呼出独立伴侣菜单与顶部居中灵动岛提示，支持九宫格布局定位、WASAPI 单进程音量控制、一键重连原房与无干扰鼠标穿透。
- **低开销即时回放与硬件录屏**：进入 Roblox Player 自动在内存中缓冲最近 30 秒 H.264/AAC 视频流，支持一键保存回放与手动持续录制，仅采集游戏进程音频（WASAPI Process Loopback）。
- **B 站直播好友联动（内置 RB-Linker）**：扫码登录 B 站并监听直播间 `#好友 用户名/ID` 弹幕，自动排队发送或通过 Roblox 好友申请，并通过顶部灵动岛在游戏中实时提醒。
- **FastFlags、字体与 Mods 管理**：支持独立配置 Player / Studio FastFlags（带公开允许列表提示）、免系统安装替换游戏内字体（内置 Inter / Noto Sans SC / JetBrains Mono 或导入自定义字体）以及安全隔离的资源包导入与还原。
- **活动追踪与 Discord Rich Presence**：从本地日志识别当前体验、服务器大致地区（可选 `ipwho.is` 查询）与「最近游玩」封面记录；支持本地 IPC 推送 Discord 游玩卡片与安全直连链接（自动屏蔽私人/预留服务器）。
- **一键缓存清理**：可视化扫描并清理 Roblox 日志、下载缓存与 Flowstrap 安装包缓存，清理前二次确认。

---

## 默认快捷键

| 快捷键 | 功能说明 | 备注 |
| :--- | :--- | :--- |
| `Alt + F` | 呼出 / 关闭游戏内叠加层菜单 | 若冲突会自动尝试 `Alt + Shift + F`，可在「集成 → 游戏内叠加层」自定义 |
| `Esc` | 关闭当前叠加层菜单并返回游戏 | 仅菜单打开时生效，关闭时立即归还焦点 |
| `Alt + Shift + S` | 保存最近 30 秒即时回放 | 仅在开启即时回放时注册，不清空当前内存缓冲 |
| `方向键` / `Shift + 方向键` | 微调叠加层组件位置 | 位于「叠加层位置」编辑模式中，步进分别为 1% 与 5% |

---

## 功能详解

### 1. 游戏内叠加层与布局自定义

保持 Flowstrap 在后台运行，进入 Roblox Player 后按 `Alt + F` 即可滑出游戏内控制面板：

- **九宫格与百分比定位**：点击控制面板顶部的「叠加层位置」，可分别调整**灵动岛**、**状态胶囊**和**控制面板**的位置，通过九宫格初定位 + 方向键微调后保存至独立的 `overlay-layout.json`（按游戏窗口可用区域百分比存储）。
- **低侵扰原生设计**：基于进程外 `SetWinEventHook` 监测前台窗口、按需注册 `RegisterHotKey`；切出游戏自动隐藏或销毁 WebView 释放内存；状态胶囊采用原生 GDI 绘制且全程鼠标穿透；各叠加窗口均请求 `WDA_EXCLUDEFROMCAPTURE`（是否遵守取决于具体录屏工具）。
- **单进程音频控制**：通过 WASAPI 直接控制对应 Roblox Player PID 的音频会话，不影响系统主音量。
- **保存并重连原房**：修改 FastFlags 后可直接触发「重连原房」，安全请求关闭原游戏窗口（最多等待 12 秒，不强杀），再复用本地已校验版本重新进入原服务器实例（受服务器满员、关闭或传送限制影响）。

### 2. 顶部灵动岛与 B 站直播联动（RB-Linker）

- **灵动岛提示**：首次在游戏前台成功注册热键时弹出当前生效快捷键提示，切回同一窗口不重复打扰；多条联动通知自动排队衔接，队列清空即释放提示窗口。
- **B 站直播好友助手**：在「集成 → B 站直播联动 → 配置」中填写直播间号与 Roblox 凭据，开启开关后在页面内扫码登录 B 站即可监听 `#好友 用户名或 ID` 弹幕并自动排队发送好友申请。
  - 自动同意与直播间公开反馈弹幕默认关闭；**注意：开启「自动同意」会处理包括历史积压在内的所有待处理申请**。
  - 待处理申请通过定时轮询获取（默认 60 秒）；关闭助手或退出 Flowstrap 会停止所有监听与处理。
- **本地加密存储**：内置的 `rb-linker-rs` 以本地库方式运行（无 HTTP 服务与终端窗口），配置与 B 站登录缓存保存在本地数据目录的 `rb-linker/` 下，均使用当前 Windows 账户的 **DPAPI** 加密，登录二维码仅驻留内存。

### 3. 即时回放与持续录制

- **默认自动缓冲**：保持 Flowstrap 与游戏内菜单开启时，Roblox Player 首次切至前台即自动在内存中缓冲最近 30 秒片段（上限 96 MiB，按关键帧裁剪，通常约 29–30 秒），无需打开菜单或活动追踪。按 `Alt + Shift + S` 或在菜单中点击保存，即输出 MP4 至 `视频\Flowstrap`。
- **持续录制**：可在游戏内菜单手动开启，与即时回放共用同一硬件编码会话，通过独立流复制封装器边录边写；在「集成 → 游戏内叠加层」可关闭自动缓冲或彻底停止本次游戏的录制与回放。
- **环境与 FFmpeg 要求**：
  - Windows Build `20348` 及以上（支持 WASAPI 进程回环）与支持硬件编码的显卡驱动（按 `NVENC → AMF → QSV` 依次尝试，无软件编码回退）。
  - 安装包**不捆绑且不自动下载 FFmpeg**。请自行将可信的 `ffmpeg.exe` 放置于 `flowstrap.exe` 同目录，或安装至 `%ProgramFiles%\ffmpeg\bin`（亦识别 `Windows` / `System32` 中的版本）。
  - 确认 FFmpeg 支持 `gfxcapture`、AAC 与对应 H.264 硬件编码器：
    ```powershell
    ffmpeg -hide_banner -h filter=gfxcapture
    ```
    检查输出中是否包含 `hwnd`、`hmonitor` 与 `display_border`。
- **采集说明**：默认仅按窗口 HWND 采集游戏画面（建议游戏使用无边框窗口模式），仅捕获 Player 进程树音频（不录麦克风、不回退系统混音）。若遇全屏黑屏，可在设置中显式授权「显示器后备」（注意：显示器后备可能录入其他顶层窗口或系统通知）。

### 4. 字体、Mods 与本地数据

- **游戏内字体**：在「Mods → 游戏内字体」中可直接选用内置的 `Inter`、`Noto Sans SC`、`JetBrains Mono`，或导入外部 `TTF / OTF / TTC`（单文件 ≤ 64 MiB，无需安装到系统）。支持替换常用游戏字体或仅替换 Builder Sans，不改动图标与表情字体，可随时「恢复默认」。
- **安全资源包（Mods）**：仅允许导入 `content` 与 `shaders` 下受支持类型的普通文件（拒绝符号链接与重解析点），所有覆盖独立存于 Flowstrap 目录，并记录恢复快照，不干扰其他启动器或系统协议注册表。
- **数据目录说明**：
  - **应用配置目录**：保存 `config.json`、`overlay-layout.json` 与 FastFlags 允许列表缓存。
  - **应用本地数据目录**：保存独立 Player/Studio 版本、下载包缓存、已导入字体、Mods、恢复备份及 DPAPI 加密的 `rb-linker/` 数据。
  - **共享设置提示**：FPS 上限设置会写入 Roblox 共享的 `GlobalBasicSettings_13.xml`，可能会同步影响其他启动器启动的 Player。

---

## 目录结构

```text
flowstrap/
├── index.html / overlay.html / island.html   # 主窗口、游戏内菜单与灵动岛入口
├── public/
│   ├── brand/                                # 亮/暗色品牌 SVG 图标
│   └── fonts/                                # 内置 OFL 字体及授权文件
├── scripts/                                  # 前端主逻辑、莫奈取色、叠加层与联动控制
├── styles/                                   # M3E 样式、设计令牌与灵动岛动效
└── src-tauri/
    ├── src/
    │   ├── deployment/                       # Roblox 安装、校验、修复与更新
    │   ├── activity/                         # 本地日志追踪与最近体验查询
    │   ├── overlay/                          # 原生热键、GDI 胶囊、WASAPI 音频与 FFmpeg 录制回放
    │   ├── discord.rs                        # Discord Rich Presence 本地 IPC
    │   ├── game_fonts.rs                     # 游戏内字体替换与还原
    │   └── linker.rs                         # RB-Linker Tauri 命令桥接与事件转发
    └── rb-linker-rs/                         # 内置无叠加层版 RB-Linker Rust 库
```

---

## 开发与构建

### 环境依赖

- [Node.js](https://nodejs.org/)（建议使用 LTS 版本）
- [Rust](https://www.rust-lang.org/) `1.88+` 与 Windows C++ 构建工具
- Microsoft Edge WebView2 运行时

### 运行与打包

```powershell
npm ci
npm run tauri:dev      # 启动桌面开发模式
npm run tauri:build    # 构建 Release 与 NSIS 安装包
```

> 仅调试前端界面可执行 `npm run dev`（浏览器预览不支持桌面配置保存、客户端安装、Mods 导入或启动 Roblox）。
> 若 Rust 安装在非标准路径，可通过 `FLOWSTRAP_RUST_BIN` 指定 `bin` 目录：
> ```powershell
> $env:FLOWSTRAP_RUST_BIN = "D:\Rust\bin"
> npm run tauri:dev
> ```

<details>
<summary><strong>开发与原生自动化测试命令（点击展开）</strong></summary>

1. **原生叠加层、音频与回放路径测试**（不启动真实游戏，仅使用测试进程窗口与音频会话）：
   ```powershell
   cargo test --release --locked --manifest-path src-tauri/Cargo.toml --lib overlay:: -- --include-ignored --test-threads=1
   ```
   可选环境变量：`FLOWSTRAP_TEST_SECONDS=35`（测试 30 秒回放裁剪）、`FLOWSTRAP_TEST_VIDEO`（指定测试视频输出目录）。

2. **灵动岛与抽屉真实 WebView 生命周期测试**（验证鼠标穿透、连续事件排队与窗口销毁，不连接 B 站或 Roblox）：
   ```powershell
   npm run build
   cargo test --release --locked --features custom-protocol --manifest-path src-tauri/Cargo.toml --lib real_webview_lifetime -- --ignored --nocapture
   ```
   > 请勿使用不同的 `TAURI_CONFIG.identifier` 覆盖常规构建；如需自定义标识，请额外设置指向默认目录之外的 `CARGO_TARGET_DIR`。

</details>

---

## 开源许可与第三方声明

- **内置 RB-Linker 库**（`src-tauri/rb-linker-rs`）：遵循 **PolyForm Noncommercial 1.0.0** 协议，详见 [src-tauri/rb-linker-rs/LICENSE](src-tauri/rb-linker-rs/LICENSE)，安装包随附 `licenses/rb-linker-rs.txt`。
  > Required Notice: `Copyright (c) 2026 RB-Linker contributors`
- **内置字体**（`public/fonts/`）：`Inter`、`Noto Sans SC` 与 `JetBrains Mono` 均遵循各自目录中随附的 SIL Open Font License (OFL) 授权。

> 免责声明：Roblox 更新、首次安装、日志格式、Discord IPC、B 站接口及多开行为均受限于对应平台与当前 Windows 系统环境。请勿向他人泄露个人的 `.ROBLOSECURITY` 凭据、B 站登录缓存或登录二维码。
