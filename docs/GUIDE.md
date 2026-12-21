# Flowstrap 详细说明与开发指南

本文件承接主页精简后的细则说明，涵盖游戏内叠加层、即时回放、RB-Linker、本地数据与测试命令。

## 启动器更新与下载加速

在「渠道与缓存 → Flowstrap 启动器更新」选择更新频道。切换后立即保存并检查更新，不改变 Roblox 的部署分支。已下载但还没安装的旧频道更新会失效。若所选频道没有更新的版本，保留当前版本，不会自动降级。

- **Daily**：跟随 `main` 上通过检查的 Windows x64 构建。版本号后附构建序号、重试次数和北京时间日期，同一天也能收到多次更新。Windows 地区为中国大陆时优先通过 GH Proxy 下载公开的 Actions 构建包，其他地区优先用 `nightly.link`。遇到 HTTP 500、连接超时、下载中断或校验失败时，自动换另一条线路重新下载同一份压缩包。只有与 GitHub 公布的 SHA-256 一致，才会提取指定版本的安装程序。
- **Alpha**：接收 Alpha 预发布版。
- **Stable**：只接收正式版。首个正式版发布前，选择此频道不会安装预发布版。

没有保存过频道时，启动器默认跟随当前安装包的频道。已登记安装的启动器会在启动时检查并下载更新，退出时安装，也可以点击「立即重启更新」。关闭到托盘不算退出。

对于 Alpha 和 Stable，Windows 地区设为中国大陆时，启动器和安装向导优先从 GH Proxy（`gh-proxy.org`）下载公开的 Flowstrap 安装包，其他地区优先直连 GitHub。首选线路 3 秒内未收到前 256 KiB 时，会同时尝试另一条线路，先收到有效数据的线路继续下载。大文件支持四段并行下载和断线续传。

版本、大小和 SHA-256 由 GitHub 直接提供，不经过 GH Proxy。允许预发布版本的客户端在 GitHub 版本接口受限时还会检查官方发布订阅源。下载或校验失败时换线路重试，校验未通过不会安装。Roblox 客户端和账号请求不走 GH Proxy。

### 版本与更新横幅

「渠道与缓存」里的当前版本图按正在运行的程序显示，不会跟着订阅频道改变。发现新版时，概览、更新设置和安装向导显示目标版本的更新图。图案随深浅色切换，颜色由频道种子色和当前主题色混合生成。

发布新 Release 时，工作流在原说明前插入适配深浅色的更新图，并附上 PNG 和 SVG。Daily 的更新图可从对应 Actions 构建的 `flowstrap-banners-v…` 单独下载，不在安装包里。

本地导图需要 Node.js 22、项目依赖和 Microsoft Edge。在仓库根目录运行：

```sh
# 从当前版本的更新日志读取上一版，同时导出深浅两套 PNG 和 SVG
npm run banner -- --changelog --pack dist/artwork
# 输出当前版本图，可指定与启动器相同的主题种子色
npm run banner -- --mode current --seed "#00AEC9" --pack dist/artwork
```

可用 `--from`、`--to` 指定新旧版本，`--channel daily|alpha|stable` 指定频道。`--ratio release`（默认）、`16x9`、`og` 的 PNG 尺寸分别是 2560×1120、2560×1440 和 2400×1260。仅需单张时，用 `--scheme light --out dist/update.png` 替换 `--pack dist/artwork`。

## 外观与时段配色

在「外观 → 莫奈动态取色」切换「固定」或「时段」。固定模式保留原种子色；时段模式按这台电脑的本地时间，在夜深、破晓、上午、日中、暮色、入夜六组克制的颜色中抽取一枚种子色，并由同一套 Material 3 Expressive 莫奈引擎生成主题色阶。每组也保留一两个偏离主色的选择，让相邻时段不只是机械的冷暖变化。

时段颜色每段确定一次，保存在本机，并在分钟检查和切回窗口时识别时段变化。同段重启不会重抽；点「再抽一枚」会在当前组换色；「用作固定色」会把当前色设为新的固定颜色。退出时段模式会恢复原来保存的固定种子色。深浅模式、对比度和主题变体仍按各自设置应用。

## 游戏内叠加层与布局

- 进入 Roblox Player 后按 `Alt + F` 呼出菜单，按同键或 `Esc` 返回游戏；若热键被占用会自动尝试 `Alt + Shift + F`，可在「集成 → 游戏内叠加层」修改。
- **位置调整**：点击控制面板顶部「叠加层位置」，分别选择灵动岛、状态胶囊或控制面板，用九宫格初定位，再用方向键微调（默认 1%，按住 `Shift` 为 5%），保存至独立的 `overlay-layout.json`。
- **状态胶囊**：默认开启。在「集成 → 状态胶囊」勾选地区与游玩时长、FPS / Ping、本地时间、录制与回放，选择标准或紧凑尺寸。背景不透明度可调至 0%，不会淡化文字和图标。显示器采集提示不受显示项开关影响。
- **数据来源**：FPS 取自 Windows 的 Player 画面提交计数或游戏日志。房间、时长和 Ping 需要活动追踪，地区还需开启服务器位置提示。Ping 优先使用游戏日志；没有读数时，仅在游戏前台对已确认的游戏服务器低频测量 ICMP 往返时间。实时读数 5 秒后失效。
- **建连耗时**：没有实时 Ping 时，「建连」显示本次进服时从选定中继到连接被接受的耗时。这是一次性测量，不是实时延迟。收到新 Ping 后会自动切换，离开房间即清除。两项都测不到时隐藏。
- **房间与音量**：展开房间卡片可分别复制 Place ID 和 Job ID。公开服务器还可复制直连链接、重连原房或重新匹配。后两项仅在确认单个 Player 和当前房间后才会请求正常退出（最多等待 12 秒，不强杀）。重新匹配由 Roblox 分配房间，可能回到原服。音量控制只作用于对应的 Player 进程。
- **截图与录制**：面板中可开关自动回放、查看录制计时，或用「一键截图」保存 PNG。截图始终只取游戏窗口，不使用显示器后备。「媒体文件夹」打开 `视频\Flowstrap`，录屏、回放和截图均保存在这里。

## 顶部灵动岛与 B 站直播联动（RB-Linker）

- 灵动岛提示进服、录制开始与结束、回放或截图保存、Discord 动态开关和好友申请。通知不抢焦点，鼠标可穿透；切出游戏和控制面板后不补发。
- 在「集成 → B 站直播联动 → 配置」填写直播间号与 Roblox 凭据，开启后在页面内扫码登录 B 站即可监听 `#好友 用户名或 ID` 弹幕排队发送好友申请。
- 手机确认后，看到「B 站登录检查通过」表示账号已验证。「直播间：已连接」表示弹幕监听已就绪。若只有直播间号有误，修改后重新开启联动即可，不必清除登录信息。
- 自动同意与直播间公开反馈默认关闭；**开启自动同意会处理所有待处理申请（含历史申请）**。待处理申请按轮询获取（默认 60 秒）。
- `src-tauri/rb-linker-rs` 作为本地库运行（无 HTTP 服务和终端），配置与 B 站登录缓存位于本地数据目录 `rb-linker/`，使用当前 Windows 账户的 DPAPI 加密，二维码仅驻留内存。

## 即时回放与持续录制（FFmpeg）

- **自动缓冲**：保持 Flowstrap 与游戏内菜单开启，Player 首次进入前台即自动在内存缓冲最近 30 秒 H.264/AAC 分组（上限 96 MiB），按 `Alt + Shift + S` 输出 MP4 至 `视频\Flowstrap`。
- **系统要求**：Windows Build `20348` 及以上、支持硬件编码（按 `NVENC → AMF → QSV` 依次尝试）的显卡驱动。
- **内置 FFmpeg**：Windows 安装包已自带 LGPL 版 `ffmpeg.exe`（安装到 `flowstrap.exe` 同目录，许可见 `licenses/ffmpeg.txt`），安装完即可使用回放与录屏。若是从源码自行构建，`npm run tauri:build` 会自动运行 `npm run prepare:ffmpeg` 下载并校验；如需改用本地版本，可设置环境变量 `FLOWSTRAP_FFMPEG_BIN` 指向你的 `ffmpeg.exe`（须支持 `hwnd`、`hmonitor`、`display_border`）：
  ```powershell
  ffmpeg -hide_banner -h filter=gfxcapture
  ```
- 默认仅按 HWND 采集游戏窗口（建议无边框窗口模式）及 Player 进程树音频；全屏黑屏时可在设置中显式授权「显示器后备」（注意可能录入其他顶层窗口或通知）。

## 更改 Roblox 安装位置

在「渠道与缓存 → Roblox 安装位置」点击「更改位置」，选择本地文件夹。例如选择 `D:\Games`，Flowstrap 将使用 `D:\Games\Flowstrap-Roblox`。首次安装前也能设置。安装位置仅在这台电脑生效，不随配置导入或重置而改变。

已有安装时，先关闭 Player 和 Studio，核对源目录、目标目录与所需空间后确认。所有渠道的客户端版本、安装包缓存和资源备份会一起迁移。复制和校验期间可取消，完成后才切换位置并清理旧文件；「恢复默认」会将它们迁回原来的应用数据目录。若目标磁盘离线，请重新连接后重试，启动器不会自动改回 C 盘。无法找回原磁盘时，可以选择「恢复默认」并确认重新安装，不会删除原磁盘的文件。Roblox 自己的日志和设置、启动器配置、账号及录屏不迁移。

## 本地数据、字体与 Mods

- **应用配置目录**：保存 `config.json`、`overlay-layout.json` 与 Player FastFlags 允许列表缓存。
- **应用本地数据目录**：保存安装位置记录、导入字体、Mods 与加密后的 `rb-linker/`。未指定其他位置时，Roblox 也安装在这里。
- **字体与 Mods**：支持内置 OFL 字体或导入外部 `TTF / OTF / TTC`（≤ 64 MiB）；Mods 仅允许 `content` / `shaders` 下受支持的普通文件，拒绝符号链接。
- **共享设置提示**：FPS 上限会写入 Roblox 共享的 `GlobalBasicSettings_13.xml`；可选的服务器大致地区查询会将服务器 IP 发往 `ipwho.is`。

### 社区 Mods

在桌面版的 **Mods → 发现社区** 中搜索包名、作者或描述，按分类和来源筛选。内置源直接读取 [Corestrap](https://github.com/selvoxel/corestrap) 的经典光标、角色音效和 [purplesstrat/skyboxes](https://github.com/purplesstrat/skyboxes) 的完整六面天空盒，按文件内容标识判断更新。首次浏览时读取公开目录，GitHub 可能限制匿名请求次数；某个源失败不影响其他源或本地管理。

**安装只写入 Mods 目录**。新包默认停用，在「已安装」里启用、保存后，下次通过 Flowstrap 启动 Player 时覆盖资源，停用后再启动可还原，不影响 Studio。相同路径按文件夹名排序，后者优先，字体设置最后应用。建议同类光标或天空盒只启用一套。自带资源的体验可能看不到变化。

「清单源」里可开关启动时检查更新（默认开启，只访问已安装包仍在使用的源），也可手动「检查更新」。不会自动下载安装。更新保留启用状态；如果修改过托管资源，请先备份并将对应目录移出 Mods，再重新安装。移除清单源不会删除已安装包。源和自动检查开关随「保存配置」持久化。

#### 发布自定义清单

提供公开的 HTTPS JSON 直链，每个源最多 1 MiB、200 个条目，最多添加 8 个源。下面是格式示例，需替换 URL 和实际 ZIP 的 64 位十六进制 SHA-256（PowerShell：`(Get-FileHash .\sample.zip -Algorithm SHA256).Hash`）。

```json
{
  "schemaVersion": 1,
  "mods": [{
    "id": "sample-cursor",
    "name": "示例指针",
    "author": "Example",
    "description": "替换默认箭头。",
    "category": "光标",
    "version": "1.0.0",
    "url": "https://example.org/sample.zip",
    "sha256": "0000000000000000000000000000000000000000000000000000000000000000"
  }]
}
```

- `author` 和 `description` 可省略。`id` 在同一清单内唯一，使用 1–80 个 ASCII 字母、数字、点、下划线或短横线。发布更新时保持清单 URL 和 ID 不变，递增语义版本（如 `1.0.1`），同时更新 ZIP 和校验值。不同源的同名包独立安装。
- ZIP 根目录直接放 `content/` 或 `shaders/`，例如 `content/textures/Cursors/KeyboardMouse/ArrowCursor.png`。不要套外层目录或附带 `mod.json`。仅允许支持的资源文件，禁止链接、路径穿越、可执行文件和重复路径。下载最多 64 MiB，解压后最多 256 MiB、2048 个条目、单文件 32 MiB。
- 清单与下载地址都须是公网 HTTPS 域名直链，不接受重定向、账号密码、非标准端口或内网地址。不要在地址中带密钥。摘要验证下载内容与清单一致，不代表发布者可信。请只添加信任的源。


## 开发与测试命令

```powershell
# 若 Rust 安装在非标准位置
$env:FLOWSTRAP_RUST_BIN = "D:\Rust\bin"
npm run tauri:dev
```

```powershell
# 原生叠加层 / 音频 / 回放路径测试（不启动游戏）
cargo test --release --locked --manifest-path src-tauri/Cargo.toml --lib overlay:: -- --include-ignored --test-threads=1

# 灵动岛与抽屉真实 WebView 生命周期测试
npm run build
cargo test --release --locked --features custom-protocol --manifest-path src-tauri/Cargo.toml --lib real_webview_lifetime -- --ignored --nocapture
```
