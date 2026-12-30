// All fields are fictional. Both the offline preview and test server use these responses.
const messages = [
  ['网络助手', '【本地测试】设备已连接至 5G 网络，当前信号良好。'],
  ['套餐提醒', '【本地测试】本月流量已使用 12 GB。此条较长的模拟短信用于检查小窗内的换行、详情页和滚动效果。'],
  ['服务中心', '【本地测试】欢迎使用移动网络服务。'],
  ['日程提醒', '【本地测试】明天下午三点安排设备巡检。'],
  ['网络助手', '【本地测试】设备已恢复连接。'],
  ['服务中心', '【本地测试】收件箱第二页。']
].map(([sender, content], i) => ({
  sender, content, id: 6 - i, timestamp: 1767247200 - i * 2700, is_read: i > 1, read: i > 1
}))

export const replies = new Map(Object.entries({
  '/api/auth/status': { logged_in: true },
  '/api/security/status': { status: 'ok', data: { is_set: true } },
  '/api/update/check': { has_update: false },
  '/api/current_band': { Code: 0, Data: {
    network_type: '5G SA', band: 'n78', arfcn: 633984, pci: 101, rsrp: -83, rsrq: -10, sinr: 21
  } },
  '/api/bands': {
    '4G_TDD': [34, 38, 39, 40, 41].map(n => ({ name: 'TDD_' + n, label: 'B' + n, locked: false })),
    '4G_FDD': [1, 3, 5, 8].map(n => ({ name: 'FDD_0' + n, label: 'B' + n, locked: false })),
    '5G': [1, 8, 28, 41, 77, 78, 79].map(n => ({
      name: 'N' + String(n).padStart(2, '0'), label: 'N' + n, locked: false
    }))
  },
  '/api/cells': { Code: 0, Error: '', Data: [
    { rat: '5G', band: 'N78', arfcn: 633984, pci: 101, rsrp: -83, rsrq: -10, sinr: 21, isServing: true },
    { rat: '5G', band: 'N78', arfcn: 633984, pci: 102, rsrp: -89, rsrq: -11.5, sinr: 16.5, isServing: false },
    { rat: '5G', band: 'N78', arfcn: 633984, pci: 103, rsrp: -94, rsrq: -13, sinr: 12, isServing: false },
    { rat: '5G', band: 'N78', arfcn: 633984, pci: 205, rsrp: -103, rsrq: -15.5, sinr: 6.5, isServing: false }
  ] },
  '/api/info': {
    hostname: 'mifi-demo', carrier: '模拟网络', machine: 'aarch64', sysname: 'Linux',
    release: 'demo', uptime: 91440, cpu_usage: 15.5, total_ram: 512, free_ram: 320,
    cached_ram: 62, thermal_temp: '39 °C', signal_strength: '87%', qci: 9,
    power_status: 'USB', battery_health: '良好', battery_capacity: '76%',
    downlink_rate: 135000, uplink_rate: 38000, sim_slot: 'slot1',
    select_network_mode: 'NR 5G/LTE auto', airplane_mode: false
  },
  '/api/data': { status: 'ok', data: { active: true } },
  '/api/roaming': { status: 'ok', data: { is_roaming: false, roaming_allowed: false } },
  '/api/get/Total': {
    tx: '4 GB', rx: '8 GB', total: '12 GB', cum_tx: '10 GB', cum_rx: '22 GB', cum_total: '32 GB'
  },
  '/api/get/set': { switch: 1, much: 100 * 1024 ** 3, reset_enabled: 1, reset_day: 1 },
  '/api/sms': messages,
  '/api/sms/sent': [],
  '/api/sms/config': { max_count: 50, max_sent_count: 10 },
  '/api/sms/fix': { enabled: false },
  '/api/sms/webhook': { enabled: false, platform: 'custom', url: '', body: '', headers: '' }
}))

export function fixturePage(index, session = true) {
  const token = session ? 'fixture-only' : ''
  const setup = '<script>localStorage.setItem("auth_token", ' + JSON.stringify(token) +
    '); if (!localStorage.theme) localStorage.theme = "dark";</script>'
  return index.replace('<head>', '<head>' + setup)
}
