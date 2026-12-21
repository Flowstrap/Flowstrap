# Changelog

## [0.1.7-alpha](https://github.com/Flowstrap/Flowstrap/compare/v0.1.6-alpha...v0.1.7-alpha) (2026-12-21)


### 新功能

* **overlay:** 在游戏内菜单切换直播间弹幕并显示开播状态 ([432fddc](https://github.com/Flowstrap/Flowstrap/commit/432fddc38d6628d19791814c9946cc5484a2fd63))
* **overlay:** 复用 RB-Linker 接入主播开播弹幕、捕获保护和快捷回复 ([3f933fc](https://github.com/Flowstrap/Flowstrap/commit/3f933fc7d5fb28f73136fbfd60079539b62e4d6a))
* **overlay:** 弹幕回复双向切换与草稿保留，新增展示模式和 NVIDIA 录制互斥 ([3e16384](https://github.com/Flowstrap/Flowstrap/commit/3e163845f3635934865bda599dca086c75554efa))
* **theme:** add time-based Monet palette mode ([acace6a](https://github.com/Flowstrap/Flowstrap/commit/acace6a7c2104f877fae80e6de33a95ee331cba3))
* **updater:** 为 Flowstrap 加入 Daily、Alpha 和 Stable 频道及 Actions 构建校验 ([e973cca](https://github.com/Flowstrap/Flowstrap/commit/e973cca4d53cc6401957ab94bd311157e7bb18c2))
* **updater:** 接入三频道版本与更新横幅并自动生成 Release 宣传图 ([ba4314e](https://github.com/Flowstrap/Flowstrap/commit/ba4314e5b92ee50156f5f0fea801a59eb05db530))
* **website:** 增加双语更新日志、版本索引与深浅色长图 ([9b33d14](https://github.com/Flowstrap/Flowstrap/commit/9b33d147b51d2ffebafc9baeed53071f7c7bfa86))


### 问题修复

* **overlay:** 修复弹幕窗口白块，支持连续回复并优化原生展开动画 ([e7be905](https://github.com/Flowstrap/Flowstrap/commit/e7be905d461e7cc043708f517fa544369c6238e1))
* **overlay:** 补齐弹幕窗主题初始化依赖的品牌图标 ([b09cf86](https://github.com/Flowstrap/Flowstrap/commit/b09cf8632559d6884131d8628be1c27b4a6f8d06))
* **overlay:** 载入 B 站观众头像，修正弹幕背景透明度并重排 M3E 回复界面 ([0b7cd37](https://github.com/Flowstrap/Flowstrap/commit/0b7cd37eef3e6d9a720af887f61b83666c6c4242))
* **tray:** 即时保存后台驻留开关，关闭主窗口前确认托盘可用 ([e5f5448](https://github.com/Flowstrap/Flowstrap/commit/e5f544891b75a041f7a8dc6c2d4fff03d961686b))
* **updater:** Daily 下载遇到 500 时自动切换 GH Proxy 与 nightly.link ([a9b8098](https://github.com/Flowstrap/Flowstrap/commit/a9b8098c3c7e7c25c329caf413010759ec65bb90))
* **website:** 修正窄屏更新日志文字带裁切和快捷键换行 ([83eed73](https://github.com/Flowstrap/Flowstrap/commit/83eed73bd4e37b647197e632a6e2a13f2fbcd20c))

## [0.1.6-alpha](https://github.com/Flowstrap/Flowstrap/compare/v0.1.5-alpha...v0.1.6-alpha) (2026-12-20)


### 新功能

* **linker:** add configurable accelerator process relay for RB-Linker ([923706c](https://github.com/Flowstrap/Flowstrap/commit/923706cdea44911c6dfa2f2a1487328c24efb706))
* **mods:** 支持社区资源浏览、安装、更新和自定义清单源 ([fc1cfa1](https://github.com/Flowstrap/Flowstrap/commit/fc1cfa18331cefbd2f046aaaf56050a31020d155))
* **tray:** add keep-in-background tray mode and re-arm overlay on restart ([6218e12](https://github.com/Flowstrap/Flowstrap/commit/6218e124ca594ee4fad0281eef5cf563ad89c208))
* 支持自定义 Roblox 安装位置与跨盘迁移 ([b887468](https://github.com/Flowstrap/Flowstrap/commit/b887468ed9b5827adfc6045a113da36301643f57))


### 问题修复

* **overlay:** animate drawer exit when clicking back into game ([6707c02](https://github.com/Flowstrap/Flowstrap/commit/6707c0299173bd92c9e5180d6341df86219975c3))
* **overlay:** 每秒复查前台窗口状态，补偿遗漏的窗口事件 ([fbb6ff8](https://github.com/Flowstrap/Flowstrap/commit/fbb6ff83655e5c4d11879482ddae177d41cab939))


### 性能优化

* **overlay:** keep drawer and island WebViews warm while game runs ([184240a](https://github.com/Flowstrap/Flowstrap/commit/184240a51a47f09a94f7e43a022e435af988541b))
* **overlay:** pace drawer slide with DWM vsync and defer startup IPC ([af475eb](https://github.com/Flowstrap/Flowstrap/commit/af475eb999e8bb4938f81c1ea2f050eaf08014ca))

## [0.1.5-alpha](https://github.com/Flowstrap/Flowstrap/compare/v0.1.4-alpha...v0.1.5-alpha) (2026-12-19)


### 问题修复

* 为启动器、安装向导和官网下载接入 GH Proxy 加速与直连回退 ([f70de8f](https://github.com/Flowstrap/Flowstrap/commit/f70de8fd649a98d5d327e403f4dbbdc0df05ddb2))
* 修复 B 站扫码登录与状态反馈，区分 HUD 实时 Ping 和建连耗时 ([e57a2e4](https://github.com/Flowstrap/Flowstrap/commit/e57a2e4115108818fc6d83a22d4542e146788df5))

## [0.1.4-alpha](https://github.com/Flowstrap/Flowstrap/compare/v0.1.3-alpha...v0.1.4-alpha) (2026-12-19)


### 新功能

* **deployment:** add custom Roblox version picker and downloader ([388e80a](https://github.com/Flowstrap/Flowstrap/commit/388e80a7d621ef3dfafb8a800622b1d7c7c21840))


### 文档更新

* simplify README tone and remove defensive caveats ([053c35c](https://github.com/Flowstrap/Flowstrap/commit/053c35cb648d5e7b345bd7ce8b1af8b1b17adfac))


### 杂项

* **release:** bump patch version while preserving -alpha suffix ([593099e](https://github.com/Flowstrap/Flowstrap/commit/593099e60e81018b85e57a00be364f39f54c16e2))
* **release:** use alpha1 prerelease numbering ([14cfc1e](https://github.com/Flowstrap/Flowstrap/commit/14cfc1eb7ea6ea908fbfeeb318e1074af12d7074))

## [0.1.3-alpha](https://github.com/Flowstrap/Flowstrap/compare/v0.1.2...v0.1.3-alpha) (2026-12-19)


### 问题修复

* 修复启动器自动更新、Player 即时更新与 HUD 性能采集和对齐 ([ee8273e](https://github.com/Flowstrap/Flowstrap/commit/ee8273e7fa51a949c3f0b3640c50e90583a87107))

## [0.1.2](https://github.com/Flowstrap/Flowstrap/compare/v0.1.1-alpha...v0.1.2) (2026-12-19)


### 新功能

* **overlay:** 重构游戏内状态胶囊、控制面板与灵动岛通知 ([9275ec5](https://github.com/Flowstrap/Flowstrap/commit/9275ec5393b28d90acebf3e63b278dd7404fe8fa))


### 文档更新

* add project status notice to README ([374bd99](https://github.com/Flowstrap/Flowstrap/commit/374bd995bf9b7995c9568157adf7b081b0889419))
* **website:** add project origin note and Discussions/Issues/PR links ([a15cb2f](https://github.com/Flowstrap/Flowstrap/commit/a15cb2f015597688a3d7dbc25ff05164f618a49d))

## [0.1.1-alpha](https://github.com/Flowstrap/Flowstrap/compare/v0.1.0...v0.1.1-alpha) (2026-12-18)


### 新功能

* add native Roblox overlay, automatic replay and RB-Linker ([bd9b3e7](https://github.com/Flowstrap/Flowstrap/commit/bd9b3e75a8def93f3740e42c06596099f6906a26))
* **installer:** add Flowstrap installer UI ([9412f76](https://github.com/Flowstrap/Flowstrap/commit/9412f76e6a1e28e77fdcdf4fb0695603ec30707d))
* **installer:** bundle LGPL ffmpeg.exe inside Windows setup package ([82f400b](https://github.com/Flowstrap/Flowstrap/commit/82f400b870eb46c9a98ed274f6dfd51399c3b3e2))
* **installer:** run the Flowstrap wizard for Windows setup and removal ([22653a4](https://github.com/Flowstrap/Flowstrap/commit/22653a4edb4ab4989d221a024596317d77ab18f2))
* **release:** use alpha prereleases before 1.0 ([a696ba8](https://github.com/Flowstrap/Flowstrap/commit/a696ba800eae427a3acd243a83e3f56e1e44fbbf))
* **ui:** upgrade to official M3E components and add beginner-friendly launcher features ([4385821](https://github.com/Flowstrap/Flowstrap/commit/438582186e3e137bba581262ddc28ded30d460dc))
* **update:** add GitHub Releases update check to launcher and installer ([d4310e0](https://github.com/Flowstrap/Flowstrap/commit/d4310e0f7ec2a0c4780132ca371e759fc10a7ae5))


### 问题修复

* **app:** disable DevTools in release builds ([2d56b93](https://github.com/Flowstrap/Flowstrap/commit/2d56b93cacf680fc4246174849ac04e8c5bc5b3b))
* **build:** use tar.exe to extract FFmpeg archive on Windows ([98c5a9c](https://github.com/Flowstrap/Flowstrap/commit/98c5a9c83d706018c5a321a0fee95c400ff17af3))
* **installer:** canonicalize shortcut target paths for 8.3 short names ([fee6b55](https://github.com/Flowstrap/Flowstrap/commit/fee6b554304c6b62a610a0345adadef6f89b25cc))


### 文档更新

* **installer:** polish README ([488b741](https://github.com/Flowstrap/Flowstrap/commit/488b741801cd33ad0b31a60ac241d3f20bfbf03c))
* remove emojis from README ([2b8def5](https://github.com/Flowstrap/Flowstrap/commit/2b8def5a18495c49135064feca69158b0c67ec83))
* restore hero badges and split guide to docs/GUIDE.md ([f9fa76d](https://github.com/Flowstrap/Flowstrap/commit/f9fa76d0285abdec227dc673654dd168fcf19f53))
* rewrite README ([1f21a8d](https://github.com/Flowstrap/Flowstrap/commit/1f21a8d9206399dc960b3772656da1d405e31c71))
* simplify README ([438d309](https://github.com/Flowstrap/Flowstrap/commit/438d3095e850bf94192ff6d6de71be0e5e48e72b))
