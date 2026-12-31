import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import {join} from 'node:path';
import {writeFile,readFile} from 'node:fs/promises';

// One vector mark for the Windows icon, title bar and island navigation.
// The Windows .ico contains 32-bit DIBs at small sizes and PNGs at large sizes.
const sharp=createRequire(import.meta.url)(process.env.LUME_SHARP_MODULE||'sharp');
const base=fileURLToPath(new URL('../',import.meta.url));
const source=join(base,'packaging','LumaDesk.svg');
const svg=await readFile(source,'utf8');
const mark=svg.match(/<g id="prism"[^>]*>[\s\S]*?<\/g>/)[0];
const white='<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="41 35 180 180">'+mark+'</svg>\n';
const assets=join(base,'platform/windows/dynamic_island/assets');
async function render(source,size){
  return sharp(Buffer.from(source),{density:288}).resize(size,size,{kernel:'lanczos3'}).ensureAlpha();
}
async function png(source,size){return (await render(source,size)).png({compressionLevel:9}).toBuffer();}
async function dib(size){
  const data=await (await render(svg,size)).raw().toBuffer();
  const row=Math.ceil(size/32)*4;
  const bmp=Buffer.alloc(40+size*size*4+row*size);
  bmp.writeUInt32LE(40,0);bmp.writeUInt32LE(size,4);bmp.writeUInt32LE(size*2,8);
  bmp.writeUInt16LE(1,12);bmp.writeUInt16LE(32,14);
  bmp.writeUInt32LE(size*size*4,20);
  for(let y=0;y<size;y++)for(let x=0;x<size;x++){
    const i=((size-1-y)*size+x)*4, o=40+(y*size+x)*4;
    bmp[o]=data[i+2];bmp[o+1]=data[i+1];bmp[o+2]=data[i];bmp[o+3]=data[i+3];
    if(!data[i+3])bmp[40+size*size*4+row*y+(x>>3)]|=128>>(x&7);
  }
  return bmp;
}
const sizes=[16,20,24,28,32,36,40,48,56,60,64,72,80,96,128,256];
const header=Buffer.alloc(6+sizes.length*16), payload=[];
header.writeUInt16LE(1,2);header.writeUInt16LE(sizes.length,4);
let at=header.length;
for(const [n,size] of sizes.entries()){
  const file=size<=64?await dib(size):await png(svg,size);
  const i=6+n*16;header[i]=header[i+1]=size&255;
  header.writeUInt16LE(1,i+4);header.writeUInt16LE(32,i+6);
  header.writeUInt32LE(file.length,i+8);header.writeUInt32LE(at,i+12);
  payload.push(file);at+=file.length;
}
await writeFile(join(base,'packaging/Lume-Prism.ico'),Buffer.concat([header,...payload]));
await writeFile(join(base,'ui/assets/lume-prism.png'),await png(svg,128));
await writeFile(join(assets,'lume-mark-white.svg'),white);
await writeFile(join(assets,'lume-mark-white.png'),await png(white,256));
// The original notification key is kept for compatibility with saved settings.
await writeFile(join(base,'ui/assets/notifications/lume.png'),await png(svg,256));
for(const [name,size] of [['Square44x44Logo',44],['Square150x150Logo',150],['StoreLogo',50]]){
  await writeFile(join(base,'packaging/notification-identity/Assets',name+'.png'),await png(svg,size));
}
console.log('Lens icon, notification tiles and native island mark compiled.');
