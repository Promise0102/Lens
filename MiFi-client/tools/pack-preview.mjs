// Rebuild the offline, read-only preview from the local UDX710-TOOLS frontend.
// Run npm ci and npm run build in upstream/web, then node tools/pack-preview.mjs.
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { strict as assert } from 'node:assert'
import { fixturePage, replies } from '../tests/fixture-data.mjs'

const local = path => new URL('../' + path, import.meta.url)
const read = path => readFileSync(local(path), 'utf8').replace(/^\uFEFF/, '')
const upstream = path => read('upstream/web/' + path)
const site = fixturePage(upstream('dist/index.html'))
assert(site.includes('fixture-only'), 'Expected an authenticated fixture session in the preview')
const routes = { '/': site }
for (const asset of readdirSync(local('upstream/web/dist/assets/')).sort()) {
  if (!/^[-\w]+\.(?:js|css)$/.test(asset)) throw new Error('Unexpected Web asset: ' + asset)
  routes['/assets/' + asset] = upstream('dist/assets/' + asset)
}
for (const [, path] of site.matchAll(/(?:href|src)="\.?(\/assets\/[^"]+)"/g)) {
  assert(routes[path]?.length, 'Missing Web asset: ' + path)
}
for (const [path, value] of replies) routes[path] = JSON.stringify(value)
assert.equal(JSON.parse(routes['/api/auth/status']).logged_in, true)
assert.equal(JSON.parse(routes['/api/sms']).length, 6)

// Preserve full notices, grouping only byte-for-byte equivalent licenses.
const lock = JSON.parse(upstream('package-lock.json'))
const grouped = new Map()
for (const [path, metadata] of Object.entries(lock.packages)) {
  if (!path || (metadata.dev && path !== 'node_modules/tailwindcss') || metadata.optional) continue
  const info = JSON.parse(upstream(path + '/package.json'))
  assert.equal(info.version, metadata.version, path + ' does not match package-lock.json')
  const files = readdirSync(local('upstream/web/' + path))
  const license = files.find(filename => /^(?:license|licence|copying)(?:\.(?:md|txt))?$/i.test(filename))
  let text
  if (license) {
    text = upstream(path + '/' + license).trim()
  } else if (info.name === '@vue/devtools-api' && info.license === 'MIT') {
    // The published devtools-api package declares MIT but omits the LICENSE file.
    const mit = upstream('node_modules/vue/LICENSE')
    const start = mit.indexOf('Permission is hereby granted')
    assert(start >= 0)
    text = [
      'MIT license • ' + info.author.name,
      info.repository.url,
      '',
      mit.slice(start).trim()
    ].join('\n')
  } else {
    throw new Error('Missing license file for ' + info.name)
  }
  if (!grouped.has(text)) grouped.set(text, [])
  grouped.get(text).push(info.name + ' ' + info.version + '  —  ' + info.license)
}

const notices = [
  'MiFi 小窗 · 离线预览开源声明',
  '',
  '离线预览使用 LeoChen 和贡献者开发的 UDX710-TOOLS 网页管理端（GPLv3）。',
  'https://github.com/LeoChen-CoreMind/UDX710-TOOLS',
  '预览版在原网页中加入本地模拟会话，使用虚构的状态、流量和短信数据。',
  '桌面端另提供窄屏样式与菜单快捷入口。',
  '',
  'Font Awesome Free 7.1.0 © 2025 Fonticons, Inc.',
  'https://fontawesome.com/license/free',
  '图标采用 CC BY 4.0，代码采用 MIT，字体文件采用 SIL OFL 1.1。',
  'https://creativecommons.org/licenses/by/4.0/',
  '',
  'UDX710-TOOLS — GNU General Public License, version 3',
  read('upstream/LICENSE').trim(),
  '',
  '前端依赖与 Tailwind CSS 许可文本'
]
for (const [text, packages] of grouped) {
  notices.push('', '-'.repeat(80), ...packages, '', text)
}

mkdirSync(local('vendor/'), { recursive: true })
for (const [file, text] of [
  ['preview.json', JSON.stringify(routes)],
  ['preview-notices.txt', notices.join('\n').replace(/\r?\n/g, '\r\n') + '\r\n']
]) {
  writeFileSync(local('vendor/' + file), text, 'utf8')
  console.log(file, Buffer.byteLength(text), 'bytes')
}
console.log(Object.keys(routes).length, 'offline responses')

