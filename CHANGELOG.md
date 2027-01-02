# Changelog

## [0.1.11-alpha](https://github.com/Flowstrap/Flowstrap/compare/v0.1.10-alpha...v0.1.11-alpha) (2027-01-02)


### 新功能

* allow updates while Roblox runs and add auto-width lyrics HUD ([ac6eb3d](https://github.com/Flowstrap/Flowstrap/commit/ac6eb3d664dc9deef49ad48c08b0a39523963a8f))
* **cdn:** prioritize Flowstrap CDN across desktop, mobile, website, and gh-proxy ([644e45b](https://github.com/Flowstrap/Flowstrap/commit/644e45b82f8117859e8260d45166144e52a25f13))
* **credits:** 鸣谢名单支持展示发电支持者的 Roblox 虚拟形象头像（xiaoph） ([1901157](https://github.com/Flowstrap/Flowstrap/commit/190115749790bd5e09ffcf6994d3ce85bf8f61b8))
* **engine:** add window and display resolution controls for Windows ([45305ae](https://github.com/Flowstrap/Flowstrap/commit/45305ae99562cc25bedcfd51e90bdc4c610d4715))
* **gh-proxy:** add Vercel CDN GitHub download accelerator and prioritize dl.flowstrap.app ([46b278a](https://github.com/Flowstrap/Flowstrap/commit/46b278a99fb9410a35e43e4b44f5512b7a154865))
* **gh-proxy:** allowlist Yatmt/CRD-APK releases for Roblox APK acceleration ([6fdcb41](https://github.com/Flowstrap/Flowstrap/commit/6fdcb41bb100dbdfe4dd7252c9a4c19b399f6045))
* **i18n:** rebuild desktop locales, add English pack and live language switcher ([e72b3ed](https://github.com/Flowstrap/Flowstrap/commit/e72b3ede97f865dbc5e5009e3943232dc091773d))
* **i18n:** use dropdown select for language picker ([faac5b1](https://github.com/Flowstrap/Flowstrap/commit/faac5b11a9cf4469049920867f4e4f482bd22c8d))
* **overlay:** add KuGou multi-source lyric lookup and simplify SMTC copy ([567f23d](https://github.com/Flowstrap/Flowstrap/commit/567f23d35ce48f8349cda1f01d9db0017c3aec2b))
* **overlay:** add SMTC synced lyrics with M3E morphing status pill ([a8765ee](https://github.com/Flowstrap/Flowstrap/commit/a8765eebf1678b1dc4e95cb882cb98a075b0b3e4))
* **overlay:** add WASAPI audio-state sync, duration backfill, and SMTC notice ([d8910f6](https://github.com/Flowstrap/Flowstrap/commit/d8910f62f2208842bfa8b15d7dc7a86301e7d44b))
* **overlay:** add zero-injection window-title fallback for NetEase, QQ Music, and KuGou ([bd37b70](https://github.com/Flowstrap/Flowstrap/commit/bd37b70e8f77952c24a58fcd0ff0e7cb8739c66f))
* **overlay:** animate recording pill with two-stage M3E spring bloom ([355b39f](https://github.com/Flowstrap/Flowstrap/commit/355b39f88556648c7b59b87f2ee5b38c4ee6b567))
* **tray:** release main WebView2 when hidden in tray after launch ([31a8543](https://github.com/Flowstrap/Flowstrap/commit/31a8543f51cd13b93495bbd7438a48cfbf35fef5))


### 问题修复

* **gh-proxy:** prevent Content-Length mismatch on gzip-encoded upstream responses ([a7e45d6](https://github.com/Flowstrap/Flowstrap/commit/a7e45d644838af262b387f690ff3748a496b0cb9))
* **i18n:** preserve source strings across switches and refresh m3e-select labels ([d217259](https://github.com/Flowstrap/Flowstrap/commit/d2172598948c2d2b22a15f191afe511688376712))
* **overlay:** discover Roblox process peers and probe any public IP via relay ([1a71b55](https://github.com/Flowstrap/Flowstrap/commit/1a71b5521149d4c822608b1b90c4577760ec0c30)), closes [#13](https://github.com/Flowstrap/Flowstrap/issues/13)
* **overlay:** exclude browsers, video players, and chat apps from SMTC polling ([e1e2299](https://github.com/Flowstrap/Flowstrap/commit/e1e229917ba1c3a3ecfbf6870ce31136fa53a8bc))
* **overlay:** prefer actively playing desktop player over paused SMTC session ([7f4d1cf](https://github.com/Flowstrap/Flowstrap/commit/7f4d1cf0a90b0736a85936631dc945db6789da92))
* **overlay:** prefer RelayIcmp over RelayTls after live UU test ([4f688dc](https://github.com/Flowstrap/Flowstrap/commit/4f688dc42de8acadc6810152a70dfa840f26eb62)), closes [#13](https://github.com/Flowstrap/Flowstrap/issues/13)
* **overlay:** route latency probe via relay and mitigate Vulkan restore freeze ([79d5b95](https://github.com/Flowstrap/Flowstrap/commit/79d5b950fd1fc2201163d89b414f49b3f60f0d17)), closes [#13](https://github.com/Flowstrap/Flowstrap/issues/13)
* route latency TLS probe via Roblox process relay and wait for E2E API ready ([41e4b86](https://github.com/Flowstrap/Flowstrap/commit/41e4b86533f47c306ab0b0f8c132502347715c4e))
* **tests:** pin zh-CN locale in Playwright E2E tests for en-US CI runners ([74d09ea](https://github.com/Flowstrap/Flowstrap/commit/74d09ea6683c5169b7304287564599be6603c166))


### 性能优化

* **cdn:** allow Roblox update checks, add edge cache headers, and prefer dl.flowstrap.app ([3b6c7aa](https://github.com/Flowstrap/Flowstrap/commit/3b6c7aafb915b1a386ebfdb564fec1c8527a8f02))
* **overlay:** cache D2D/DWrite renderer with VSync pacing and fix Spotify/NetEase lyrics sync ([d86e884](https://github.com/Flowstrap/Flowstrap/commit/d86e8845023074ca2b3b32d300b7d27b209a7a8c))


### 文档更新

* **website:** add Flowstrap Mobile 0.1.3 and 0.1.4 changelog entries and banner links ([d4a3980](https://github.com/Flowstrap/Flowstrap/commit/d4a3980ecd8286e22838259264d8478a118a48bd))

## [0.1.10-alpha](https://github.com/Flowstrap/Flowstrap/compare/v0.1.9-alpha...v0.1.10-alpha) (2026-12-27)


### 新功能

* **about,website:** 重构桌面端关于与鸣谢页，接入官方 QQ 群并统一改为 Flowstrap 社区署名 ([f41b566](https://github.com/Flowstrap/Flowstrap/commit/f41b566c4fff7a04595f795beeed2c1e46e54ea1))
* add launcher About and credits pages with shared Afdian sponsor endpoint ([e8af84c](https://github.com/Flowstrap/Flowstrap/commit/e8af84c6e82651ce5b8801e443d251ace0988283))
* **website:** add localized About pages and shared Afdian supporter gallery ([d4c1eb6](https://github.com/Flowstrap/Flowstrap/commit/d4c1eb60bacb95d0bf380c92bd0b7e6e83c8796e))


### 问题修复

* **accounts:** LIVE 正式分支启动 URI 省略 channel 参数，修复 Roblox 客户端拉取配置 403 ([f8f1cb1](https://github.com/Flowstrap/Flowstrap/commit/f8f1cb1cc1e1a18d9a6efc3b79874f9264f7e3f7))
* **overlay:** 修复切出游戏后叠加层 WebView2 无限创建销毁死循环，并优化硬件编码与展示层占用 ([f129a12](https://github.com/Flowstrap/Flowstrap/commit/f129a1276ccfff3e0892ab43147798f6087c6047))


### 性能优化

* **desktop:** 优化后台驻留与轮询线程的 CPU 与磁盘占用 ([b587d14](https://github.com/Flowstrap/Flowstrap/commit/b587d1437f5531c05f637ca07cd40a36ea6ebac5))


### 文档更新

* **website:** 更新桌面端与移动端中英文更新日志 ([e6f94dd](https://github.com/Flowstrap/Flowstrap/commit/e6f94ddcda6da08afcf1fddaf4d038bb3b5b808b))

## [0.1.9-alpha](https://github.com/Flowstrap/Flowstrap/compare/v0.1.8-alpha...v0.1.9-alpha) (2026-12-26)


### 新功能

* **engine:** 为游戏帧率上限新增无限制（9999）选项 ([4eddde7](https://github.com/Flowstrap/Flowstrap/commit/4eddde77330af4db6797f304cb263310b4ba7f4d))
* **network:** 将加速器转发层复用至客户端更新、下载与启动票据获取 ([a6d4cfc](https://github.com/Flowstrap/Flowstrap/commit/a6d4cfc0887e172de08248ba185825959ef78ec8))
* **website:** split Android site into localized pages and use official Afdian mark ([3fde5b6](https://github.com/Flowstrap/Flowstrap/commit/3fde5b683b17fd5a84bf7ef3a0f8774bb898d3e1))
* **website:** 优化官网 SEO（sitemap、robots、结构化数据与元信息） ([bccb5c8](https://github.com/Flowstrap/Flowstrap/commit/bccb5c88ac3970f09300f149e10eea058b55627a))
* **website:** 在官网添加爱发电与开发者 GitHub 入口 ([e4766dd](https://github.com/Flowstrap/Flowstrap/commit/e4766dd576adcaa50196814a1a07e38451f0e14d))
* **website:** 按爱发电官方规范嵌入创作者赞助卡片 ([a1ff41b](https://github.com/Flowstrap/Flowstrap/commit/a1ff41b613c9838962ba087a3014dc5aab816121))
* **website:** 接入必应 IndexNow 密钥验证与自动推送 ([d6cdbfd](https://github.com/Flowstrap/Flowstrap/commit/d6cdbfda3ca079264e173c964c1933aab7c7e241))


### 问题修复

* **accounts:** 启动账号获取票据优先走加速器转发层并支持游戏进程回退 ([de501bf](https://github.com/Flowstrap/Flowstrap/commit/de501bfdb5c455361bb65ec724c3fbd34105aab3))
* **website:** catch up desktop release notes and place Android guide beside Root requirements ([d24b8e9](https://github.com/Flowstrap/Flowstrap/commit/d24b8e95c58b7c5e810d6fda31c3f3c3ff94a0ff))


### 性能优化

* **website:** 为移动端 Daily 构建提供 GH Proxy 加速下载 ([18e99b5](https://github.com/Flowstrap/Flowstrap/commit/18e99b5ef092502771338c6a95bcaa43a1711c52))


### 文档更新

* **readme:** 重置 Windows 启动器 README 为 M3E Bento 卡片并接入自动刷新 ([e5ccd18](https://github.com/Flowstrap/Flowstrap/commit/e5ccd18f6cc3061a33ee8179139ff42db3d4a523))

## [0.1.8-alpha](https://github.com/Flowstrap/Flowstrap/compare/v0.1.7-alpha...v0.1.8-alpha) (2026-12-24)


### 新功能

* **accounts:** 将启动账号管理独立为专用页面并支持筛选与关联总览 ([8b39279](https://github.com/Flowstrap/Flowstrap/commit/8b39279a82881c1c1d2bd9bfb039bf92c67f44cb))
* **accounts:** 持久化缓存 Roblox 头像并自动后台补拉 ([f88050d](https://github.com/Flowstrap/Flowstrap/commit/f88050d6d606b587c00fd82cd330e29d6cd19960))
* **accounts:** 新增主页启动账号管理、DPAPI 凭据库与 RB-Linker 关联监测 ([08b4287](https://github.com/Flowstrap/Flowstrap/commit/08b4287766075de7def56cfb7381c5f6005217c9))
* **appearance:** 重构外观页面为等高双栏 M3E Bento 布局 ([d39de13](https://github.com/Flowstrap/Flowstrap/commit/d39de13a055e0b0a4175788d0326a842d079a734))
* **mods,theme:** 社区 Mods 查询下载接入国内镜像加速并优化自定义莫奈取色 ([c86d5fa](https://github.com/Flowstrap/Flowstrap/commit/c86d5fab3447bc41a023c99176623f74054f4e1a))
* **mods:** 完善 GameBanana 数据源并新增社区资源缩略图与多图预览 ([7396c64](https://github.com/Flowstrap/Flowstrap/commit/7396c643137be716b18fdce9674649d8e9a90ee5))
* **mods:** 社区 Mod 下载接入流式进度事件与卡片实时进度条 ([735fc2a](https://github.com/Flowstrap/Flowstrap/commit/735fc2a7f13b46fb1161a41a38a37519ccc5b0d6))
* **mods:** 社区目录支持浏览、MD5 校验与安装 GameBanana Roblox 资源 ([25987a4](https://github.com/Flowstrap/Flowstrap/commit/25987a423d62f90bb4e164ed478aae862d8c3697))
* **update:** 合并更新横幅为一体化卡片并加入 M3E Expressive 动态动效 ([b7b167c](https://github.com/Flowstrap/Flowstrap/commit/b7b167cd57e83d66cabc566ce4905822cb5d8004))
* **website:** add bilingual M3E Flowstrap Mobile showcase and download page ([6cba27d](https://github.com/Flowstrap/Flowstrap/commit/6cba27dd831d4bff3f9bc2c98385fee19f162e1f))


### 问题修复

* **accounts:** 修复启动票据 HTTP 415 并优化账号管理页 M3E 布局 ([40f3a3b](https://github.com/Flowstrap/Flowstrap/commit/40f3a3b7c4ce33b46d5e8396193ac91dbfb1a28b))
* **accounts:** 修复官方登录窗口 Cookie 读取、系统代理探测与状态提示 ([bfc3e58](https://github.com/Flowstrap/Flowstrap/commit/bfc3e5827c61137565f0e3fec0354d9c7d427773))
* **overlay:** 修复状态胶囊 Ping 固定不变，支持同机房边缘节点与 TLS 探测回退 ([85d0f7f](https://github.com/Flowstrap/Flowstrap/commit/85d0f7f9a64e50844a1880e1c5942aa218d4d1ac))
* **protocol:** 单实例互斥与协议深链热转发，避免多开启动器 ([290f426](https://github.com/Flowstrap/Flowstrap/commit/290f4265be1a65eddf9f733271de7cc92777559b))
* **protocol:** 支持通用 roblox:// 应用内深链并排除 mobile 目录 ([4f638c8](https://github.com/Flowstrap/Flowstrap/commit/4f638c811e1c6e8119d5f40641fd264e4109c04e))
* **theme:** 让应用内版本横幅完全融入当前莫奈主题色系 ([d3d7867](https://github.com/Flowstrap/Flowstrap/commit/d3d7867fce880e7794efae2ad31428dfe6bc84c0))


### 性能优化

* **update:** 为 Daily 下载启用 4 路并发 Range 分片、慢线竞速与断点续传 ([311c852](https://github.com/Flowstrap/Flowstrap/commit/311c85284d1c54f4a30d00e4a6acfd0787721613))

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
