# Flowstrap

Flowstrap 是一个面向 Windows 的 Roblox Player 与 Studio 启动器。界面使用 Vite 和 Material 3 Expressive 构建，桌面窗口由 Tauri 2 提供。前端入口在 `scripts/app.js`，本地后端在 `src-tauri/src`。

## 已接入功能

- 首次安装、版本检查与更新 Roblox Player 和 Studio。客户端安装到 Flowstrap 自己的数据目录，并在启动前验证下载包的清单、大小、MD5 与 Roblox Corporation Authenticode 签名。
- 按当前渠道实时检查本地安装状态。删掉客户端后无需重启 Flowstrap；启动时会自动安装，缺少必要文件或原有签名无效时会自动修复。关闭更新检查不关闭修复。已安装的客户端因缺少依赖、映像损坏或启动后立即异常退出时，最多自动修复并重试一次。正常退出、系统拒绝访问或已有实例运行时不会触发二次启动。
- 按配置启动 Player、Studio，或使用 Place ID 启动体验。多开只是实验性地请求另一个 Player 进程，是否能同时运行由 Roblox 客户端决定。
- 保存界面主题、渠道、引擎预设、FastFlags、字体、资源包、外部应用及集成设置。启动时先保存当前配置。
- 对 Player 和 Studio 尝试写入所有格式有效的 FastFlags。公开允许列表只用于提示；名单外或 Roblox 已不再识别的设置仍由用户决定是否尝试，客户端可能忽略。Studio 使用独立的本地设置文件。
- 将资源包导入 Flowstrap 的 Mods 目录。资源包只能包含 `content` 或 `shaders` 下允许类型的普通文件，拒绝链接文件和不受支持的文件类型。
- 对 Player 字体、Mods 覆盖和 Flowstrap 管理的 FastFlags 保存恢复记录。恢复时保留用户后来修改过的值。
- Player/Studio 进程状态独立于活动追踪持续监测；可选的活动追踪从 Roblox Player 日志读取已确认的加入记录。追踪开关立即生效，保存配置后会在下次启动保留；最近体验保存在本地。
- 「最近游玩」会根据可见记录的 Place ID 向 Roblox 查询所属体验及公开图标，不依赖 Discord。旧记录无需重新游玩；图标只在当前会话缓存，不写入配置。网络不可用时显示手柄图标，不影响加入。
- 启动准备阶段可取消，网络请求和包体下载均响应取消信号，下载中断时临时文件会自动清理。启动进程提交给 Windows 后不再承诺可撤回。
- 服务器位置是可选的大致区域查询，会把服务器 IP 发送给 ipwho.is，不提供延迟测量。
- Discord Rich Presence 使用自己的 Discord Application ID 与桌面客户端本地通信，无需令牌或密钥。卡片请求显示 Roblox、体验名称、封面、创作者和游玩时长；部分客户端可能显示该 ID 注册的应用名。仅启用「加入」时发送当前地图和服务器实例的链接，识别到私人或预留服务器时不发送。
- 扫描并清理所选 Roblox 日志、下载缓存或 Flowstrap 安装包缓存。清理操作不可撤销，执行前会显示确认。

## 游戏内叠加层（Windows）

保持 Flowstrap 运行。进入 Roblox Player 后按 `Alt + F`，按同一组合键或 `Esc` 返回游戏。若默认键已被其他程序占用，会尝试 `Alt + Shift + F`；「集成 → 游戏内叠加层」可改键、查看冲突、关闭菜单或停止录制。改键即时生效，保存配置后跨启动保留。仅回放开启时注册保存键（默认 `Alt + Shift + S`）。

**调整位置**：按 `Alt + F`，点控制面板顶部的「叠加层位置」。选择灵动岛、状态胶囊或控制面板，点预览图的九宫格定位，再用箭头按钮或方向键微调（每次 1%，按住 `Shift` 为 5%）。可依次调整多个组件，最后点「保存位置」。返回、取消或直接退出都不保存。控制面板本身在下次打开时移动，游戏画面上的组件不可拖动。位置按游戏窗口可用空间的百分比保存在独立的 `overlay-layout.json` 中。

- 按快捷键才创建独立的 Tauri 菜单，主题与内容就绪后默认从游戏客户区右侧滑入。`SetWinEventHook` 在进程外接收前台变化，消息线程按需注册/注销 `RegisterHotKey`；收到热键后再次校验前台。切到其他应用时隐藏，不拉回焦点。主动关闭时立即还焦点，沿原方向滑出后销毁窗口和 WebView；切出游戏或禁用时直接销毁。系统开启减少动态效果时跳过滑动。可选的原生 GDI 胶囊仅在有状态时创建，跟随主题颜色，不激活、鼠标穿透，无内容时销毁。菜单、状态胶囊和灵动岛都请求 `WDA_EXCLUDEFROMCAPTURE`，并非所有录屏工具都遵守它。
- 开启「活动追踪」后从现有 Player 日志识别 Place ID 和 Job ID，地区仍需单独开启「服务器位置提示」。直连链接不依赖 Discord；无法确认实例、识别到私人/预留房间时不提供加入操作。房间标识不写入配置和最近游戏记录。Discord 快捷开关使用已有的 Application ID 和活动追踪设置。
- 「重连原房」和 FastFlags 页「保存并重连原房」使用当前启动器设置。保存后核对房间及进程，仅向对应 Player 窗口发送正常关闭请求，最多等 12 秒，不强制结束。然后走原有的签名验证、修复和启动流程，优先复用本地版本，不重复启动联动程序。客户端可能忽略部分参数；服务器满员、关闭或传送限制都可能使重连失败。
- 音量与静音通过 WASAPI 控制匹配 Player PID 的播放会话，不调整系统主音量。没有可用会话时，等游戏开始播放声音再打开菜单。

### 灵动岛与 RB-Linker

在 Player 前台首次成功注册菜单快捷键时，灵动岛显示实际生效的按键（包括备用键）。切回同一个游戏窗口不会重复提示。灵动岛、控制面板和状态胶囊互相独立；没有好友事件就不演示好友消息。连续事件等待前一条退出动画完成再显示，队列为空即释放提示窗，不停止联动服务。`island.html` 在普通浏览器里默认是空白页。

「集成 → B 站直播联动 → 配置」单独保存直播间号与本人的 Roblox 凭据。打开好友助手开关后，如无有效登录缓存，在同一页面用 B 站客户端扫码确认。助手会对 `#好友 用户名或 ID` 弹幕排队发送 Roblox 好友申请。自动同意和直播间公开反馈默认关闭；**开启自动同意会处理所有待处理申请，包括历史申请**。不开启时，首次成功查询记录基线，之后只提示新增申请。收到申请依赖 Roblox 查询（默认 60 秒），不是即时推送。关掉助手或退出 Flowstrap 会停止监听、登录和处理。关闭游戏内菜单只关闭游戏提示，不代替停止助手。

- `src-tauri/rb-linker-rs` 是本地库，不启动 HTTP 服务或终端。配置和 B 站登录缓存位于应用本地数据目录的 `rb-linker` 子目录，分别用当前 Windows 用户的 DPAPI 加密。二维码只在登录过程中保留于内存。不要把账号凭据、缓存或登录二维码分享给别人。
- 主窗口命令为 `rb_linker_get_config`、`rb_linker_save_config`、`rb_linker_start`、`rb_linker_stop`、`rb_linker_status`、`rb_linker_qr`、`rb_linker_logout`。主窗口收到 `rb-linker-event` 和状态更新；灵动岛只收到提示类型、显示所需的用户名或热键及主题。`friend_request_failed` 和 `friend_request_exists` 不触发成功提示。
- RB-Linker 使用 PolyForm Noncommercial 1.0.0，见 [LICENSE](src-tauri/rb-linker-rs/LICENSE)，安装包随附 `licenses/rb-linker-rs.txt`。Required Notice: Copyright (c) 2026 RB-Linker contributors

### 录制与回放

**即时回放默认开启，持续录制仍需手动开始。** 保持 Flowstrap 和游戏内菜单功能开启，Roblox Player 首次进入前台即开始内存缓冲，不需要打开菜单或开启活动追踪。按 `Alt + F` 点击「保存最近 30 秒」，也可以直接按 `Alt + Shift + S`。保存不会清空缓冲，后台缓冲本身不常驻显示胶囊。

在「集成 → 游戏内叠加层」中可关闭「自动缓冲即时回放」并保存配置；此开关不影响已开始的持续录制。点击「本次游戏停止录制和回放」则同时停止两者，切回当前 Player 不会自动重启。游戏窗口退出或更换时释放旧缓冲。

需要支持进程回环的 Windows（build 20348 及以上）、可用的显卡驱动，以及包含 `gfxcapture`、AAC 和相应 H.264 硬件编码器的 FFmpeg。安装包不捆绑 FFmpeg；把可信的 `ffmpeg.exe` 放在 `flowstrap.exe` 同目录，或安装到 `%ProgramFiles%\ffmpeg\bin`。也识别 Windows 目录及 System32 中已有的版本。不执行来自前端的路径，不自动下载程序。可用 `ffmpeg -hide_banner -h filter=gfxcapture` 检查是否支持 `hwnd`、`hmonitor` 和 `display_border`。

- 窗口采集由 FFmpeg 的 Windows Graphics Capture 源按 HWND 完成，限制为 60 fps，按 NVENC → AMF → QSV 依次试编码。音频是 WASAPI Process Loopback 的 Player 进程树，不打开麦克风、不回退到系统混音；游戏本身播放的语音也属于游戏音频。音频采集与管道写入分线程，以有界队列吸收编码阻塞，不用线程延迟估算音频缺口。视频与回放共用一个硬件编码会话，没有软件视频编码后备。
- 回放只在保存时输出到 `视频\Flowstrap` 下的 MP4。内存只保留已编码的 H.264/AAC 分组；以时间戳裁到最近 30 秒并从关键帧开始，通常约 29–30 秒，预热不足则只保存已缓冲的部分。另设 96 MiB 分组上限。持续录制由单独的流复制封装器边录边写，停止时发布文件。
- 默认仅采集游戏窗口。**显示器后备可能录入其他窗口或通知**，必须显式授权；仅在启动采集时、游戏覆盖整屏且低分辨率检测连续近黑时改用同屏采集。前台切走、退出全屏、换屏或关闭许可会停止显示器采集。纯黑加载画面也可能触发判断。黄色边框仅请求关闭，不修改系统的捕获授权。独占全屏不一定能显示外部窗口，建议无边框窗口模式。

维护入口：`src-tauri/src/overlay/` 中 `native.rs` 管理前台与按键，`hud.rs` 负责胶囊，`audio.rs` 负责音量/回环，`capture/` 分离会话控制、FFmpeg 和回放分组。`overlay.html` 与 `scripts/overlay.js` 是菜单，`scripts/overlay-settings.js` 对接主窗口。`cargo test --release --locked --manifest-path src-tauri/Cargo.toml --lib overlay:: -- --include-ignored --test-threads=1` 会用测试进程自己的窗口和音频会话验证原生路径，不会启动游戏。设置 `FLOWSTRAP_TEST_SECONDS=35` 可测试回放裁剪；`FLOWSTRAP_TEST_VIDEO` 可指定测试输出目录，否则使用临时目录。

在桌面测试灵动岛和抽屉：先运行 `npm run build`，再运行 `cargo test --release --locked --features custom-protocol --manifest-path src-tauri/Cargo.toml --lib real_webview_lifetime -- --ignored --nocapture`。该测试只在测试进程内切换独立标识，使用空白窗口验证鼠标穿透、连续事件、创建、退出和销毁，不连接 B 站或 Roblox。请勿用不同的 `TAURI_CONFIG.identifier` 覆盖常规构建；需要自定义标识时必须另设项目默认输出目录之外的 `CARGO_TARGET_DIR`。

## 本地数据

- Tauri 的应用配置目录保存 `config.json` 与 Player FastFlags 允许列表缓存。
- Tauri 的应用本地数据目录保存独立的 Player 与 Studio 版本、下载包缓存、已导入字体、Mods 和恢复备份。
- 修复时从官方 CDN 获取清单，复用通过校验的缓存包。新副本在临时目录通过文件与签名检查后才切换；原版本的残留文件和覆盖备份保留在对应渠道目录下的 `.replaced-*` 中。
- 活动追踪从 `%LOCALAPPDATA%\Roblox\logs` 读取地图和体验 ID，通过 Roblox 公开接口查询体验信息，开启 Discord 后才查询封面。FPS 上限设置会改写 Roblox 共享的 `GlobalBasicSettings_13.xml`，所以也可能影响其他启动器启动的 Player。
- 关闭活动追踪会立即停止读取新的活动记录与位置查询，但不会清除已有记录。清理游玩记录只会清理 Flowstrap 保存的数据。

## 字体与资源包

内置字体文件及对应授权文件位于 `public/fonts`。随附的 Inter、Noto Sans SC 和 JetBrains Mono 字体遵循各自目录中的 OFL 授权。在「Mods → 游戏内字体」中可选择内置字体，也可导入 TTF、OTF、TTC（单文件不超过 64 MiB），无需安装到系统。配置备份只保存字体名和校验标识，换电脑时需要重新导入字体文件。

可选择替换常用游戏字体或仅替换 Builder Sans。不会改写图标和表情字体，游戏自行加载的字体可能不受影响。选择「恢复默认」后，下次由 Flowstrap 启动 Player 时恢复原资源。启动器本身和 Studio 不使用这项覆盖。

导入的 Mods 会复制到 Flowstrap 自己的目录，不会改动 Voidstrap 或其他启动器的文件和协议注册表。覆盖文件在下次启动时应用，关闭资源包后会按恢复记录撤销 Flowstrap 的覆盖。

## 开发与构建

先安装 Node.js、Rust、Windows C++ 构建工具和 Tauri 所需的 WebView2 运行时，再执行：

```powershell
npm ci
npm run tauri:dev
npm run tauri:build
```

仅构建前端预览可以使用 `npm run dev`。网页预览无法保存桌面配置、安装客户端、导入 Mods 或启动 Roblox。正式使用请通过 Tauri 桌面版运行。

`tauri:dev` 和 `tauri:build` 会自动选择可用的 Rust 工具链，并在 Windows 上加入仓库附带的 MinGW 工具目录；不会修改系统级 `PATH`。开发运行时按 `Ctrl+C` 会清理本次启动的 Tauri/Vite 子进程，避免遗留服务继续占用 1420 端口。如果 Rust 安装在非标准位置，可将 `FLOWSTRAP_RUST_BIN` 指向包含 `cargo` 与 `rustc` 的 `bin` 目录，例如：

```powershell
$env:FLOWSTRAP_RUST_BIN = "D:\Rust\bin"
npm run tauri:dev
```

没有配置 Discord Application ID，或未运行 Discord 桌面客户端时，不会建立 Rich Presence。Roblox 更新、首次安装、服务器日志格式、Discord IPC 和多开是否可用取决于 Roblox、Discord 和当前 Windows 环境。
