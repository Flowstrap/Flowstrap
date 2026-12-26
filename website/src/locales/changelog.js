// Dates are the calendar dates in CHANGELOG.md, or the date stamped on a Daily build.
// A Daily entry covers the changes since the preceding entry, not a tagged release.
// Each localized section contains its heading followed by the corresponding sentences.
export const history = [
  {
    version: 'Daily #149', run: '51900887304', date: '2026-12-26', icon: 'gauge',
    sections: [
      {
        zh: ['后台与叠加层性能', '修复切出 Roblox 后游戏内菜单 WebView2 反复创建销毁导致的高 CPU 占用问题。隐藏到托盘时自动挂起主窗口渲染进程，并降低后台进程快照与磁盘扫描频率。硬件编码录制加入低负载预设，展示层在无可见叠加元素时跳过全画幅清零。'],
        en: ['Background and overlay performance', 'Fixed an infinite create-and-destroy loop on the in-game menu WebView2 when switching away from Roblox. Hiding to the system tray now suspends the main renderer, while background process snapshots and disk checks run far less frequently. Hardware capture now uses low-overhead presets, and showcase skips full-frame clears when no overlay layer is visible.'],
      },
      {
        zh: ['账号启动修复', 'LIVE 正式分支生成账号启动链接时不再附带 +channel:LIVE，修复 Roblox 客户端请求无效配置桶返回 HTTP 403 的问题。'],
        en: ['Account launch fix', 'Account launch URIs on the LIVE channel now omit +channel:LIVE, fixing an HTTP 403 error when Roblox Player fetches production client settings.'],
      },
    ],
  },
  {
    version: '0.1.9-alpha', date: '2026-12-26', icon: 'hub',
    sections: [
      {
        zh: ['加速器转发层复用', '将进程名转发层扩展到 Roblox 客户端版本检测、安装包下载、历史版本拉取与账号启动票据获取。自动模式在直连失败时自动回退转发层，可在「渠道与缓存」切换网络通道、选择或自定义转发进程名，并一键测试接管状态。'],
        en: ['Shared accelerator relay', 'Extended the process-name TCP relay to Roblox update checks, client downloads, version history, and account launch tickets. Auto mode falls back to the relay when direct requests fail, and Deployment settings now include network mode selection, custom relay process names, and a one-click probe.'],
      },
      {
        zh: ['账号票据与游戏进程回退', '使用启动账号获取票据时优先走已由加速器接管的转发层，并在需要时自动回退至 RobloxPlayerBeta.exe（拉起真实客户端前退出工作进程），减少仅加速游戏进程时出现的 403 问题。'],
        en: ['Account tickets and game-process fallback', 'Launch ticket requests now prefer an accelerator-intercepted relay and fall back to RobloxPlayerBeta.exe when needed (exiting before the real client starts), preventing 403 failures under game-process-only accelerators.'],
      },
      {
        zh: ['游戏帧率无限制', '引擎设置中的游戏帧率上限新增「无限制（9999）」选项。'],
        en: ['Unlimited FPS cap', 'Added an Unlimited (9999) option to the in-game frame rate cap in Engine settings.'],
      },
    ],
  },
  {
    version: '0.1.8-alpha', date: '2026-12-24', icon: 'users',
    sections: [
      {
        zh: ['启动账号管理', '在独立的账号页筛选 Roblox 账号、查看 RB-Linker 关联状态，回到主页即可选择启动账号。凭据由 Windows DPAPI 加密保存，头像会缓存在本机。修复了部分登录窗口无法读取登录状态，以及启动时返回 HTTP 415 的问题。'],
        en: ['Launch accounts', 'Filter Roblox accounts and check RB-Linker connections on the new Accounts page, then choose an account on Home. Windows DPAPI protects saved credentials. Avatars are cached locally. Fixed sign-in detection and an HTTP 415 error when launching.'],
      },
      {
        zh: ['社区 Mods', '在社区目录浏览 GameBanana 的 Roblox 资源，点开缩略图可预览多张图片。下载时可查看进度，安装前会校验文件的 MD5。国内用户也可通过镜像查询和下载资源。'],
        en: ['Community mods', 'Browse Roblox resources from GameBanana and open thumbnails to preview multiple images. Track downloads on each card. Flowstrap checks the MD5 digest before installation. A mirror is available for browsing and downloading in China.'],
      },
      {
        zh: ['更新与外观', '更新提示和下载进度合并到同一张卡片，颜色跟随当前主题。每日构建支持分段并行下载和断点续传。外观页改为双栏布局，并改进了自定义莫奈取色。'],
        en: ['Updates and appearance', 'One card now shows update notices and download progress in your theme colors. Daily builds support parallel downloads and resume. Appearance now uses two columns and improves custom Monet color selection.'],
      },
      {
        zh: ['游戏链接与延迟', '打开 roblox:// 链接时，已运行的启动器会接手处理，避免重复打开窗口。修复了游戏内状态胶囊的 Ping 值不变的问题。'],
        en: ['Game links and latency', 'An open launcher now handles roblox:// links without starting another instance. Fixed a stuck ping reading in the in-game status pill.'],
      },
    ],
  },
  {
    version: '0.1.7-alpha', date: '2026-12-21', icon: 'replay',
    sections: [
      {
        zh: ['直播弹幕与回复', '主播可在游戏内菜单查看开播状态、开关哔哩哔哩弹幕。按 Alt + J 切换回复模式，退出回复时保留草稿。新增展示模式，修复弹幕窗口出现白块和连续回复中断的问题。'],
        en: ['Live chat and replies', 'Streamers can check live status and toggle Bilibili chat from the in-game menu. Press Alt + J to switch reply mode without losing your draft. Added a presentation mode and fixed white patches and interrupted replies.'],
      },
      {
        zh: ['更新频道与时段配色', '可在 Daily、Alpha 和 Stable 之间切换。每日构建下载遇到 HTTP 500 时会尝试其他下载线路。新增按时段切换的莫奈配色，后台驻留设置也会立即保存。'],
        en: ['Update channels and scheduled colors', 'Choose Daily, Alpha or Stable. Daily downloads try another source after an HTTP 500 error. Monet colors can now change with the time of day. Tray preferences are saved immediately.'],
      },
    ],
  },
  {
    version: 'Daily #66', run: '50710015380', date: '2026-12-21', icon: 'replay',
    sections: [
      {
        art: 'chat',
        zh: [
          '哔哩哔哩直播弹幕',
          '主播可在游戏内查看和回复弹幕。',
          '默认回复快捷键为 Alt + J。',
          '弹幕窗口仅在直播期间显示，并受系统捕获保护。',
          '窗口位置、弹幕条数、背景透明度和头像显示均可设置。',
        ],
        en: [
          'Bilibili live chat',
          'Streamers can read and reply to Bilibili messages in the game. The default reply shortcut is Alt + J.',
          'The chat window appears only during a live stream and only when Windows capture protection is active.',
          'Settings control its position, message count, background opacity and display of viewer avatars.',
        ],
      },
      {
        art: 'channels',
        zh: [
          '更新频道',
          '三个频道分别提供每日构建版、测试版和正式版。',
          '切换频道不会自动降级。Daily 版本号含日期和构建号。',
          '版本横幅的配色取决于频道和启动器主题。',
        ],
        en: [
          'Update channels',
          'The launcher offers Daily, Alpha and Stable channels. Switching channels does not downgrade an installation.',
          'Daily versions include the build date and number. Banner colors reflect the channel and launcher theme.',
        ],
      },
      {
        zh: [
          '下载与后台运行',
          '下载 Daily 版本时，若服务器返回 HTTP 500、连接超时或文件校验失败，启动器会切换下载线路。',
          '此版本修复了后台运行设置未即时生效的问题。',
        ],
        en: [
          'Downloads and background mode',
          'Daily downloads switch to a second source after an HTTP 500 response, a timeout or a failed integrity check.',
          'This build fixed an issue that caused the launcher to exit when its window closed despite background mode being enabled.',
        ],
      },
    ],
  },
  {
    version: '0.1.6-alpha', date: '2026-12-20', icon: 'puzzle',
    sections: [
      {
        art: 'storage',
        zh: [
          'Roblox 安装位置',
          'Roblox 的安装目录可由用户指定。',
          '跨盘迁移时，Player、Studio、安装包缓存和资源备份一并转移。',
        ],
        en: [
          'Roblox installation location',
          'The launcher can move a Roblox installation to another drive, including Player, Studio, cached installers and resource backups.',
        ],
      },
      {
        zh: ['社区资源', '资源库支持浏览、安装和更新资源包，可自定义清单源。'],
        en: ['Community mods', 'Users can browse, install and update community resource packs and specify their own catalog source.'],
      },
      {
        zh: ['直播联动', 'RB-Linker 可通过游戏加速器转发 Roblox 请求。'],
        en: ['Stream integration', 'RB-Linker can route Roblox requests through a game accelerator.'],
      },
      {
        zh: ['系统托盘', '主窗口关闭后，启动器可在系统托盘中继续运行。'],
        en: ['System tray', 'The launcher can remain in the system tray after the main window closes.'],
      },
      {
        zh: ['游戏内叠加层', '游戏菜单和灵动岛改为预加载。游戏重启后，叠加层会重新启用。启动器每秒检查一次前台窗口。'],
        en: ['In-game overlay', 'The launcher preloads the game menu and notification island. It re-enables the overlay when the game restarts and checks the foreground window once a second.'],
      },
    ],
  },
  {
    version: '0.1.5-alpha', date: '2026-12-19', icon: 'globe',
    sections: [{
      zh: [
        '下载加速与登录状态',
        '启动器、安装向导和官网增加了 GH Proxy 下载线路。',
        '哔哩哔哩扫码登录后，启动器会刷新登录状态。',
        '状态胶囊分别标示实时延迟（Ping）和建连耗时。',
      ],
      en: [
        'Downloads and sign-in status',
        'The launcher, installer and website added GH Proxy as an alternative download source.',
        'This release fixed a stale status message after Bilibili QR sign-in. The HUD now distinguishes live ping from the time taken to establish a connection.',
      ],
    }],
  },
  {
    version: '0.1.4-alpha', date: '2026-12-19', icon: 'refresh',
    sections: [{
      zh: ['Roblox 版本选择', '用户可从列表中选择并锁定 Roblox 的历史版本，也可输入版本哈希值下载指定版本。'],
      en: ['Roblox version selection', 'Users can pin a version from the Roblox release history or download a specific version by entering its hash.'],
    }],
  },
  {
    version: '0.1.3-alpha', date: '2026-12-19', icon: 'download',
    sections: [{
      zh: [
        '自动更新',
        'Flowstrap 在启动时下载更新，退出时安装。',
        'Player 可在检查更新后直接安装，无须启动游戏。',
        '此版本修正了帧率和延迟的读数，并对齐了图标。',
      ],
      en: [
        'Automatic updates',
        'The launcher downloads updates on startup and installs them on exit. A Player update check can install the new version without starting the game.',
        'This release corrected the frame rate and latency readings and icon alignment in the HUD.',
      ],
    }],
  },
  {
    version: '0.1.2', date: '2026-12-19', icon: 'gamepad',
    sections: [{
      zh: [
        '游戏内叠加层',
        '状态胶囊显示服务器地区、帧率、游玩及录制时长。',
        '控制面板支持截图、保存回放和公开服务器重新匹配。',
        '灵动岛显示加入服务器、录制及好友申请等通知。',
      ],
      en: [
        'In-game overlay',
        'The HUD displays server region, session duration, frame rate and recording time.',
        'The control panel supports screenshots, saving replays and matchmaking on public servers. The notification island reports server joins, recording events and friend requests.',
      ],
    }],
  },
  {
    version: '0.1.1-alpha', date: '2026-12-18', icon: 'replay',
    sections: [{
      zh: [
        '即时回放与直播联动',
        '启动器采用 Material 3 Expressive 组件，增设游戏菜单。',
        '即时回放可保存最近 30 秒的游戏画面。',
        'RB-Linker 可根据直播间弹幕发送 Roblox 好友申请。',
        '安装包内置 FFmpeg，安装向导可检查启动器更新。',
      ],
      en: [
        'Instant replay and stream integration',
        'The launcher adopted Material 3 Expressive components and added an in-game menu. Instant replay saves the last 30 seconds of gameplay.',
        'RB-Linker can send Roblox friend requests in response to live chat commands. The Windows installer includes FFmpeg and checks for launcher updates.',
      ],
    }],
  },
];
