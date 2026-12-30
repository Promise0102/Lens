// One still from the native Wallpaper Engine reader. Never load a wallpaper URL,
// run project scripts or expose the path of a local file to the page.
const manager = document.querySelector('#app');
let revision = 0, decoding = null;
globalThis.chrome?.webview?.addEventListener('message', async ({data}) => {
  if (data?.version !== 1 || data.type !== 'desktop-still' || typeof data.jpeg !== 'string') return;
  const current = ++revision;
  if (decoding) {
    decoding.removeAttribute('src');
    decoding = null;
  }
  if (!data.jpeg) {
    manager.classList.remove('has-still');
    manager.style.removeProperty('--desktop-still');
    return;
  }
  if (data.jpeg.length > 3000000 || !/^[A-Za-z0-9+/]+=*$/.test(data.jpeg)) return;
  const image = new Image();
  decoding = image;
  image.src = 'data:image/jpeg;base64,' + data.jpeg;
  try { await image.decode(); } catch { return; }
  finally { if (decoding === image) decoding = null; }
  if (current !== revision || !image.naturalWidth) return;
  manager.style.setProperty('--desktop-still','url("'+image.src+'")');
  manager.classList.add('has-still');
});
