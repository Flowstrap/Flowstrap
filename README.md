# Flowstrap

Flowstrap 是一个面向 Windows 的 Roblox Player 与 Studio 启动器。界面使用 Vite 和 Material 3 Expressive 构建，桌面窗口由 Tauri 2 提供。前端入口在 `scripts/app.js`，本地后端在 `src-tauri/src`。

## 已接入功能

- 首次安装、版本检查与更新 Roblox Player 和 Studio。客户端安装到 Flowstrap 自己的数据目录，并在启动前验证下载包的清单、大小、MD5 与 Roblox Corporation Authenticode 签名。
- 按配置启动 Player、Studio，或使用 Place ID 启动体验。多开只是实验性地请求另一个 Player 进程，是否能同时运行由 Roblox 客户端决定。
- 保存界面主题、渠道、引擎预设、FastFlags、字体、资源包、外部应用及集成设置。启动时先保存当前配置。
- 对 Player 和 Studio 尝试写入所有格式有效的 FastFlags。公开允许列表只用于提示；名单外或 Roblox 已不再识别的设置仍由用户决定是否尝试，客户端可能忽略。Studio 使用独立的本地设置文件。
- 将资源包导入 Flowstrap 的 Mods 目录。资源包只能包含 `content` 或 `shaders` 下允许类型的普通文件，拒绝链接文件和不受支持的文件类型。
- 对 Player 字体、Mods 覆盖和 Flowstrap 管理的 FastFlags 保存恢复记录。恢复时保留用户后来修改过的值。
- Player/Studio 进程状态独立于活动追踪持续监测；可选的活动追踪从 Roblox Player 日志读取已确认的加入记录。追踪开关立即生效，保存配置后会在下次启动保留；最近体验保存在本地。
- 启动准备阶段可取消，网络请求和包体下载均响应取消信号，下载中断时临时文件会自动清理。启动进程提交给 Windows 后不再承诺可撤回。
- 服务器位置是可选的大致区域查询，会把服务器 IP 发送给 ipwho.is，不提供延迟测量。
- 可选的 Discord Rich Presence 通过 Discord 本地 IPC 工作。使用加入按钮时需要提供 Discord Application ID。无需令牌或密钥。
- 扫描并清理所选 Roblox 日志、下载缓存或 Flowstrap 安装包缓存。清理操作不可撤销，执行前会显示确认。

## 本地数据

- Tauri 的应用配置目录保存 `config.json` 与 Player FastFlags 允许列表缓存。
- Tauri 的应用本地数据目录保存独立的 Player 与 Studio 版本、下载包缓存、Mods 和恢复备份。
- 活动追踪读取 `%LOCALAPPDATA%\Roblox\logs`。FPS 上限设置会改写 Roblox 共享的 `GlobalBasicSettings_13.xml`，所以也可能影响其他启动器启动的 Player。
- 关闭活动追踪会立即停止读取新的活动记录与位置查询，但不会清除已有记录。清理游玩记录只会清理 Flowstrap 保存的数据。

## 字体与资源包

内置字体文件及对应授权文件位于 `public/fonts`。随附的 Inter、Noto Sans SC 和 JetBrains Mono 字体遵循各自目录中的 OFL 授权。应用只在 Roblox Player 资源目录中覆盖 Builder Sans 引用。选择 Builder Sans 或关闭对应覆盖后，下一次启动会恢复原资源。

导入的 Mods 会复制到 Flowstrap 自己的目录，不会改动 Voidstrap 或其他启动器的文件和协议注册表。覆盖文件在下次启动时应用，关闭资源包后会按恢复记录撤销 Flowstrap 的覆盖。

## 开发与构建

先安装 Node.js、Rust、Windows C++ 构建工具和 Tauri 所需的 WebView2 运行时，再执行：

```powershell
npm ci
npm run tauri:dev
npm run tauri:build
```

仅构建前端预览可以使用 `npm run dev`。网页预览无法保存桌面配置、安装客户端、导入 Mods 或启动 Roblox。正式使用请通过 Tauri 桌面版运行。

没有配置 Discord Application ID，或未运行 Discord 桌面客户端时，不会建立 Rich Presence。Roblox 更新、首次安装、服务器日志格式、Discord IPC 和多开是否可用取决于 Roblox、Discord 和当前 Windows 环境。
