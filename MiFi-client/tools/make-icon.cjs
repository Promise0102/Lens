// Desktop and router have separate visual identities.
const fs = require('node:fs')
const path = require('node:path')
const sharp = require('sharp')
const client = path.resolve(__dirname,'..')
const root = path.dirname(client)
const native = path.join(root,'Lumedesktop-1.1.7','native-rebuild')
const sizes=[16,20,24,32,40,48,64,96,128,256]
async function encode(svg,widget) {
  const frames=[]
  for (const n of sizes) {
    const art = widget && n < 24 ? svg.replace('stroke-width="19.5"','stroke-width="24"').replace('r="15.5"','r="18"') : svg
    const frame = await sharp(Buffer.from(art),{density:288}).resize(n,n).png().toBuffer()
    frames.push(frame)
  }
  const header=Buffer.alloc(6+16*sizes.length)
  header.writeUInt16LE(1,2)
  header.writeUInt16LE(sizes.length,4)
  let offset=header.length
  sizes.forEach((n,i)=>{
    const p=6+i*16
    header[p]=header[p+1]=n%256
    header.writeUInt16LE(1,p+4)
    header.writeUInt16LE(32,p+6)
    header.writeUInt32LE(frames[i].length,p+8)
    header.writeUInt32LE(offset,p+12)
    offset+=frames[i].length
  })
  return {ico:Buffer.concat([header,...frames]),png:frames.at(-1)}
}
async function build() {
  const wifi=await encode(fs.readFileSync(path.join(client,'src','Lume-MiFi.svg'),'utf8'),true)
  fs.writeFileSync(path.join(client,'src','mifi.ico'),wifi.ico)
  if (fs.existsSync(native)) {
    const main=await encode(fs.readFileSync(path.join(native,'packaging','lume-local.svg'),'utf8'),false)
    fs.writeFileSync(path.join(native,'packaging','Lume-Prism.ico'),main.ico)
    fs.writeFileSync(path.join(native,'ui','assets','lume-prism.png'),main.png)
  }
}
build().catch(e=>{ console.error(e); process.exitCode=1 })

