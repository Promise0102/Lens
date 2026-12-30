// Static test fixture. Build ../upstream/web first, then run node tests/mock-router.mjs.
// Both endpoints are loopback-only and read-only. No proxy or device access.
import { readFileSync, readdirSync } from 'node:fs'
import { createServer } from 'node:http'
import { fixturePage, replies } from './fixture-data.mjs'

const dist = new URL('../upstream/web/dist/', import.meta.url)
const index = readFileSync(new URL('index.html', dist), 'utf8')
const assets = new Map()
for (const file of readdirSync(new URL('assets/', dist))) {
  if (!/^[-\w]+\.(?:js|css)$/.test(file)) continue
  assets.set('/assets/' + file, readFileSync(new URL('assets/' + file, dist)))
}

function serve(port, session) {
  const origin = '127.0.0.1:' + port
  const html = fixturePage(index, session)
  createServer((req, res) => {
    const path = req.url.split('?')[0]
    res.setHeader('Cache-Control', 'no-store')
    res.setHeader('Content-Security-Policy', "default-src 'self'; connect-src 'self'; script-src 'self' 'unsafe-inline' 'unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; form-action 'none'; object-src 'none'")
    const send = (type, body, status = 200) => {
      res.writeHead(status, { 'Content-Type': type + '; charset=utf-8' })
      res.end(body)
    }
    const json = (obj, status) => send('application/json', JSON.stringify(obj), status)
    if (req.headers.host !== origin) return json({ error: 'Invalid host' }, 400)
    if (!['GET', 'HEAD'].includes(req.method)) return json({ error: '只读模拟服务' }, 405)
    if (path === '/' || path === '/index.html') return send('text/html', html)
    if (assets.has(path)) return send(path.endsWith('.css') ? 'text/css' : 'text/javascript', assets.get(path))
    if (path === '/api/auth/status') return json(session ? replies.get(path) : { logged_in: false })
    if (session && replies.has(path)) return json(replies.get(path))
    return json({ error: 'No fixture for this path' }, 404)
  }).listen(port, '127.0.0.1', () => {
    console.log('http://' + origin + '/  ' + (session ? 'mock session' : 'login screen only'))
  })
}

if (process.argv.includes('--recovery')) {
  serve(17679, true)
} else {
  serve(17677, true)
  serve(17678, false)
}
