// Dates are the calendar dates in CHANGELOG.md, or the date stamped on a Daily build.
// A Daily entry covers the changes since the preceding entry, not a tagged release.
// Each localized section contains its heading followed by the corresponding sentences.
export const history = [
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
