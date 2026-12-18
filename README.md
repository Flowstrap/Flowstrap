# Flowstrap Installer UI

Flowstrap 精简安装程序界面（`@m3e/web` + 纯色莫奈配色）。

## 目录结构

```text
flowstrap-installer-ui/
├── index.html
├── assets/
│   ├── installer-icon.svg         # 深色版 512x512 安装器图标（八瓣曲奇 + 液态 S 波浪倾斜方框）
│   └── installer-icon-light.svg   # 浅色版 512x512 安装器图标
├── styles/
│   ├── tokens.css
│   └── installer.css
└── scripts/
    ├── icons.js
    ├── monet.js
    └── installer.js         # window.FlowstrapInstallerAPI
```

## 接入后端 (`window.FlowstrapInstallerAPI`)

```js
window.FlowstrapInstallerAPI.on('start', (evt) => {
  evt.preventDefault(); // 交由 Tauri / Electron 后端驱动进度
  const { mode, options, uninstallOptions } = evt.detail;
});
window.FlowstrapInstallerAPI.on('browseDirectory', (evt) => {
  evt.preventDefault();
  // 选中目录后调用 window.FlowstrapInstallerAPI.setInstallPath(dir)
});
window.FlowstrapInstallerAPI.on('launch', () => {});
window.FlowstrapInstallerAPI.on('close', () => {});

window.FlowstrapInstallerAPI.setProgress({ percent: 60, stepIndex: 1 });
window.FlowstrapInstallerAPI.complete();
```
