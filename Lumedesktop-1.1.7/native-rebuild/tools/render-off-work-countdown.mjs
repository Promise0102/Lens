import {writeFileSync} from 'node:fs';

// Five soft timer clicks followed by a longer confirmation sound. No audio samples.
const rate = 24000, pcm = Buffer.alloc(6 * rate * 2);
for (let i = 0; i < pcm.length / 2; ++i) {
  const t = i % rate / rate, end = i >= 5 * rate;
  const envelope = (1 - Math.exp(-t * 620)) * Math.exp(-t * (end ? 7 : 38));
  const pulse = 2 * Math.PI * (end ? 960 : 760) * t;
  const sample = Math.sin(pulse) + .25 * Math.sin(2.68 * pulse) * Math.exp(-t * 58);
  pcm.writeInt16LE(Math.round(7000 * sample * envelope), i * 2);
}
const header = Buffer.alloc(44);
header.write('RIFF'); header.writeUInt32LE(pcm.length + 36, 4);
header.write('WAVEfmt ', 8); header.writeUInt32LE(16, 16);
header.writeUInt16LE(1, 20); header.writeUInt16LE(1, 22);
header.writeUInt32LE(rate, 24); header.writeUInt32LE(rate * 2, 28);
header.writeUInt16LE(2, 32); header.writeUInt16LE(16, 34);
header.write('data', 36); header.writeUInt32LE(pcm.length, 40);
writeFileSync(new URL('../ui/assets/notifications/off-work-countdown.wav', import.meta.url), Buffer.concat([header, pcm]));
