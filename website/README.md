# Flowstrap 官网

Vite 构建时为以下十八个入口预生成完整的静态 HTML，网页端只负责主题、交互和版本查询。官网不加载 Tauri、访问本机的启动器配置或分发本地测试包。

| 页面 | 简体中文 | English |
| --- | --- | --- |
| 关于 Windows 版 | `/about/` | `/en/about/` |
| 关于 Android 版 | `/mobile/about/` | `/en/mobile/about/` |
| 首页 | `/` | `/en/` |
| 移动端首页 | `/mobile/` | `/en/mobile/` |
| 移动端下载 | `/mobile/download/` | `/en/mobile/download/` |
| 权限与常见问题 | `/mobile/guide/` | `/en/mobile/guide/` |
| 移动端更新日志 | `/mobile/changelog/` | `/en/mobile/changelog/` |
| 下载 | `/download/` | `/en/download/` |
| 更新日志 | `/changelog/` | `/en/changelog/` |

移动端开发记录维护在 `src/locales/mobile.js` 的 `mobileHistory`，每条链接到移动端仓库的对应提交。

## 本地预览

在本目录执行，推荐 Node.js 24：

```sh
npm ci
npm run dev
# 或预览生产构建
npm run build
npm run preview
```

开发和预览均使用与线上相同的 `/api/release` 和 `/api/mobile-release` 处理器。请通过 HTTP 打开，不要双击 HTML 文件。各入口文件中的标记交给 `vite.config.js` 处理，正文模板在 `src/components/`，中英文文案在 `src/locales/`。

## Vercel

1. 将包含本目录的 Git 仓库导入 Vercel，设置 **Root Directory** 为 `website`。不要选用仓库根目录的桌面端构建。
2. Framework 选 **Vite**，Install Command 为 `npm ci`，Build Command 为 `npm run build`，Output Directory 为 `dist`。使用 Node.js 24；普通构建无需安装 Chrome、Rust、桌面端依赖或读取父目录。
3. 如已确定正式域名，将 `SITE_URL` 设置为带 `https://` 的站点根地址，并重新构建。未设置时，使用 `VERCEL_PROJECT_PRODUCTION_URL` 生成 canonical、双语替代链接、分享图地址、结构化数据（JSON-LD）、`robots.txt` 与 `sitemap.xml`。两者皆无时本地使用相对站点路径且不输出 canonical 与 `sitemap.xml`。
4. 仓库内置 IndexNow 密钥文件（`public/4eda67e35922460faf8be6f106e6da50.txt`）与通知脚本（`npm run indexnow`）。GitHub Actions 默认以 `https://flowstrap.app`（可通过仓库变量 `SITE_URL` 覆盖）在每次推送 `website/` 到 `main` 后自动通知必应 IndexNow 重新抓取全部 18 个页面。
5. 先检查 Preview 的十八个页面、语言切换、`/api/release` 和 `/api/mobile-release`，再按需发布。`api/release.js` 与 `api/mobile-release.js` 作为 Vercel Function 与静态页面一起部署；只上传 `dist` 不会部署版本接口。无需 SPA 重写或 GitHub 密钥。

## 维护更新日志

在仓库的 `website/src/locales/changelog.js` 中维护中英文日志。同一版本在两种语言下应使用相同的锚点 ID，方便读者切换语言后继续查看该版本。站内日志随官网构建更新，不依赖 `/api/release`。`run` 仅用于每日构建并指向相应的 Actions 记录，其余条目链接至对应 GitHub Release。长图链接使用最新收录版本的 GitHub Release 附件。若版本接口返回尚未收录的新正式版或测试版，日志页会先显示发布说明链接，双语摘要仍需手动撰写。下载页仍提供 GitHub 原始发布说明和安装包链接。

## 发布安装包

版本接口并行读取 `Flowstrap/Flowstrap` 的最新正式 Release 和最近 20 条发布记录。测试版选取其中发布时间最新、已提供安装包的公开预发布版本，忽略草稿。上传完成且非空的 `Flowstrap_<版本>_x64-setup.exe` 必须来自该仓库、该标签的 Releases 下载路径。标签使用字母、数字、下划线、点、加号或连字符，例如 `v0.1.1-alpha`。安装包随 GitHub Release 发布，不要放进网站的 `public` 目录。

`/api/release` 顶层字段仍表示正式版，可下载的测试版放在可选的 `preview` 中。两者都可用时正式版排在前面，分别展示安装包、日期、大小、更新说明及可用的 SHA-256。只有测试版时直接显示「下载测试版」和稳定性提醒。两者都不可用时显示构建指引、版本记录或重试入口。正常响应配置 300 秒 Vercel CDN 缓存，错误和部分失败不缓存。

下载页保留 GitHub 直连。有 GitHub SHA-256 且文件名与标签一致时，正式版和测试版还会显示「GH Proxy 加速」。只有点击该链接才会访问 `gh-proxy.org`，不会将版本查询或校验值来源切换到第三方。

移动端下载页（`/mobile/download/`、`/en/mobile/download/`）通过 `/api/mobile-release` 并行查询 `Flowstrap/Flowstrap-Mobile` 的正式 Release、最新公开预发布 APK 以及 `main` 分支最新未过期的每日构建 Actions 产物（经由 `nightly.link` 提供 ZIP 下载）。GH Proxy 加速仅对带有 GitHub SHA-256 校验值的正式/测试 APK 启用。

## 主题与素材维护

- 主题选择保存在本站 `localStorage` 中，八种颜色与明暗模式在首页、下载页、更新日志、浏览器图标和截图之间共享。未手选模式时跟随系统。截图展示的是现有中文客户端，游戏名、画面和回放通知为演示示例。
- 主题种子见 `src/seeds.js`。每套图标由启动器自己的 `FlowstrapMonet` 生成。`src/styles/palettes.css` 和 `public/screenshots/` 是已提交即可使用的预生成资源；实际页面只加载所选配色对应的图集。不要直接手改生成的 CSS。
- 如需更新界面素材：先在仓库根目录运行桌面前端 `npm run build`，再在此目录执行 `npm run capture`。脚本使用隔离浏览器上下文和匿名示例状态，仅读取本地页面，不启动游戏或安装程序。建议使用 Windows 和 Chrome；也可设置 `CHROME_BIN` 指向 Chromium 可执行文件。
- 修改中文文案后运行 `npm run fonts`，从启动器的三个字体生成 WOFF2 子集。许可说明保留于 `public/fonts/`。素材更新命令不参与 Vercel 构建流程。

## 检查

```sh
npm test
npm run build
npm run test:ui
```

接口测试使用固定数据。浏览器测试使用已安装的 Chrome（可用 `CHROME_BIN` 指定），覆盖 320–1920px 的十八个页面、版本索引与双语锚点跳转、八组明暗配色、图标与截图一致性、键盘操作、主题记忆、版本状态、重试和复制校验值。截图输出到本地 `test-results/`，不会随站点发布。浏览器测试中模拟版本响应，不下载或运行任何软件。

## 启动器鸣谢名单

在 Vercel 官网项目的 Production 环境变量中设置 `AFDIAN_USER_ID` 和 `AFDIAN_TOKEN`，重新部署后检查 `/api/supporters`。不要使用 VITE_ 前缀，也不要将密钥写入客户端或提交到仓库。

启用后，接口公开该创作者账号的赞助者昵称。请事先告知赞助者署名规则。接口跳过上游标记为匿名的记录，可用 `AFDIAN_HIDDEN_IDS` 填写需隐藏的用户 ID，多个 ID 用逗号分隔。返回结果按账号去重，缓存五分钟。若有多个项目共用同一创作者账号，名单会包含其他项目的支持者。

未配置时返回 unconfigured。正常查询返回 ready 和 names 数组。上游异常返回 HTTP 502，客户端可手动刷新。
