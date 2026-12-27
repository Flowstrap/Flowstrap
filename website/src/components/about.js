import { icon } from './icons.js';
import { logo } from './preview.js';

function bouquet() {
  const blooms = [[95,162,64,7],[359,145,70,5],[216,90,79,10]];
  return `<svg class="bouquet" viewBox="0 0 460 330" aria-hidden="true">
    <g fill="none" stroke="var(--primary)" stroke-width="10" stroke-linecap="round">
      <path d="M223 340 Q225 218 95 162 M247 340 Q244 224 359 145 M235 340 Q246 184 216 90"/>
    </g>
    <path fill="var(--primary)" d="M218 328Q113 336 86 250Q188 233 218 328M255 315Q278 219 394 236Q352 329 255 315"/>
    ${blooms.map(([x,y,r,n],i)=>`<g transform="translate(${x} ${y}) rotate(${i*23})">
      <g class="blossom" style="--delay:${i*90}ms" fill="${['var(--lavender-ink)','var(--tide-4)','var(--primary)'][i]}">
        ${Array.from({length:n},(_,k)=>`<ellipse cy="-${r*.51}" rx="${r*(n===5?.41:.29)}" ry="${r*.55}" transform="rotate(${360*k/n})"/>`).join('')}
        <circle r="${r*.39}" fill="${['var(--lavender)','var(--ink)','var(--on-primary)'][i]}"/>
      </g></g>`).join('')}
    <path fill="var(--lavender-ink)" d="M83 22Q83 60 45 60Q83 60 83 98Q83 60 121 60Q83 60 83 22M326 12Q326 39 299 39Q326 39 326 66Q326 39 353 39Q326 39 326 12"/>
  </svg>`;
}

const qqGroup = 'https://qm.qq.com/q/bBTqDm2XL2';

export function aboutPage(language, mobile, t, repo) {
  const zh = language === 'zh';
  const product = mobile ? 'Flowstrap Mobile' : 'Flowstrap';
  const platform = mobile ? 'Android' : 'Windows';
  return `<div class="about wrap">
    <section class="about-intro">
      <div>
        <h1 id="content" tabindex="-1">${t.about} ${product}</h1>
        <p>${zh ? `${product} 是由 Flowstrap 社区为 ${platform} 开发的开源 Roblox 启动器。` : `${product} is an open-source Roblox launcher for ${platform}, developed by the Flowstrap Community.`}</p>
        <div class="about-links">
          <a href="${repo}" rel="noopener noreferrer">${icon('github')}${zh?'查看源码':'Source code'}</a>
          <a href="${qqGroup}" rel="noopener noreferrer">${icon('qq')}${t.qqGroup}</a>
          <a href="${repo}/discussions" rel="noopener noreferrer">${icon('users')}${t.discussionsLabel}</a>
          <a href="${repo}/issues" rel="noopener noreferrer">${t.report}${icon('external')}</a>
        </div>
      </div>
      ${logo()}
    </section>
    <section id="credits" aria-labelledby="credits-title">
      <div class="thanks">
        <div>
          <h2 id="credits-title">${zh?'感谢每一位发电的朋友':'Thank you, supporters'}</h2>
          <p>${zh?'在爱发电支持 Flowstrap 的朋友，可以在这里和启动器的鸣谢页看到自己的昵称。':'If you support Flowstrap on Afdian, your name appears here and in the launcher credits.'}</p>
          <a class="button primary" href="https://afdian.com/a/Yatmt" rel="noreferrer">${icon('afdian')}${t.sponsorLabel}${icon('external')}</a>
        </div>
        ${bouquet()}
      </div>
      <div class="credits-bar">
        <h3>${zh?'鸣谢名单':'Supporters'}</h3>
        <span role="status" id="support-status"></span>
        <button type="button" class="text-link" id="retry-support" hidden>${icon('refresh')}${zh?'重试':'Retry'}</button>
      </div>
      <noscript>${zh?'开启 JavaScript 即可查看名单。':'Enable JavaScript to view the list.'}</noscript>
      <ul id="supporters"></ul>
      <button type="button" class="button tonal" id="more-support" hidden>${zh?'显示更多':'Show more'}</button>
    </section>
  </div>`;
}
