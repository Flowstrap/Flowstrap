<div align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="./assets/installer-icon-light.svg">
    <source media="(prefers-color-scheme: dark)" srcset="./assets/installer-icon.svg">
    <img src="./assets/installer-icon.svg" width="96" height="96" alt="Flowstrap Installer Icon">
  </picture>

  <h1>Flowstrap Installer</h1>
  <p>Flowstrap 的配套安装程序前端界面，基于 <code>@m3e/web</code> 与纯色莫奈配色。</p>

  <p>
    <img src="https://img.shields.io/badge/Material_3-Expressive-004E5D?style=flat-square&labelColor=151C1E" alt="Material 3 Expressive">
    <img src="https://img.shields.io/badge/UI-@m3e%2Fweb-00687B?style=flat-square&labelColor=151C1E" alt="@m3e/web">
    <img src="https://img.shields.io/badge/Branch-install-334A50?style=flat-square&labelColor=151C1E" alt="Branch install">
  </p>
</div>

## 简介

本分支存放 **Flowstrap** 的独立安装器 UI 源码。整体参考 Bloxstrap / Fishstrap 的克制路线，只保留安装与卸载真正需要的步骤，并预留了 `window.FlowstrapInstallerAPI`，方便直接套进 Tauri、Electron 或其他本地安装器外壳里使用。

## 界面流程

| 步骤 | 说明 |
| :--- | :--- |
| **1. 开始** | 展示安装器图标与主操作，点击 **安装** 直接按默认配置执行，下拉菜单可切到 **自定义** 或 **卸载**。 |
| **2. 选项** | 设置安装目录，按需开关 **桌面快捷方式**、**开始菜单快捷方式** 与 **关联 `roblox://` 协议**；卸载模式提供保留配置与恢复默认协议选项。 |
| **3. 安装 / 卸载** | 使用 M3E 变形加载指示器、波浪进度条与步骤状态列表展示当前进度，支持取消操作。 |
| **4. 完成** | 显示最终安装路径，可直接点击 **启动 Flowstrap** 或关闭安装程序。 |

## 设计风格

- **纯色莫奈色阶**：完全依赖 `surface`、`surface-container`、`primary-container` 等纯色块区分层级，不使用渐变、1px 细边框和发光阴影。
- **M3E 交互组件**：采用 Split Button、Expressive 分段列表、变形 Loading Indicator 与波浪线性进度条，内置深浅色实时切换。
- **同源图标**：沿用 Flowstrap 主应用的双层八瓣曲奇外轮廓与液态 S 波浪倾斜方框，右下角加入下载箭头角标，仓库内同时提供深色与浅色两套 512×512 SVG。

## 目录结构

```text
.
├── index.html                    # 安装程序主页面
├── assets/
│   ├── installer-icon.svg        # 深色版安装器图标（512×512 SVG）
│   └── installer-icon-light.svg  # 浅色版安装器图标（512×512 SVG）
├── styles/
│   ├── tokens.css                # M3E 圆角、弹簧曲线与莫奈色阶 Token
│   └── installer.css             # 布局与组件样式
└── scripts/
    ├── icons.js                  # 内联 UI 小图标（离线可用）
    ├── monet.js                  # 莫奈动态取色计算
    └── installer.js              # 向导状态机与 window.FlowstrapInstallerAPI
```

## 本地预览

无需构建步骤，直接用任意静态服务器打开当前目录即可体验完整流程（未接后端时会自动运行模拟进度）：

```bash
npx serve .
```

或直接在浏览器中打开 `index.html`。

## 后端桥接 (`window.FlowstrapInstallerAPI`)

接入 Tauri / Electron 后，在 `start` 事件中调用 `evt.preventDefault()` 即可接管内置模拟进度，由本地后端实时回传状态：

```js
// 接管安装 / 卸载流程
window.FlowstrapInstallerAPI.on('start', (evt) => {
  evt.preventDefault();
  const { mode, options, uninstallOptions } = evt.detail;
  // 调用后端开始执行
});

// 弹出系统文件夹选择器
window.FlowstrapInstallerAPI.on('browseDirectory', (evt) => {
  evt.preventDefault();
  // 选中目录后写回界面：
  // window.FlowstrapInstallerAPI.setInstallPath(selectedDir);
});

// 监听完成页动作
window.FlowstrapInstallerAPI.on('launch', () => { /* 启动 Flowstrap */ });
window.FlowstrapInstallerAPI.on('close', () => { /* 关闭窗口 */ });

// 后端推送实时进度与完成状态
window.FlowstrapInstallerAPI.setProgress({ percent: 60, stepIndex: 1 });
window.FlowstrapInstallerAPI.complete();
```

| 接口 | 用途 |
| :--- | :--- |
| `getState()` | 读取当前模式、路径、开关与主题配置 |
| `setInstallPath(path)` | 更新界面显示的安装路径 |
| `setTheme({ seed, scheme, variant })` | 同步主程序的莫奈种子色与深浅色 |
| `setProgress({ percent, stepIndex })` | 更新进度百分比与当前执行步骤 |
| `complete()` / `fail(msg)` | 切到完成页，或中止任务并弹出提示 |
| `on(event, fn)` | 订阅 `start`、`cancel`、`browseDirectory`、`launch`、`close` 等事件 |

## 相关链接

- 主仓库：[Yatmt/flowstrap](https://github.com/Yatmt/flowstrap)
- 主程序分支：[`main`](https://github.com/Yatmt/flowstrap/tree/main)
