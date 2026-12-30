// Wait for the local desktop controls to be laid out before the native host
// reveals its window. Startup does not depend on any remote image or service.
export async function prepareInitialView(root) {
  const doc = root.ownerDocument;
  await doc.fonts.ready;
  await new Promise(resolve => doc.defaultView.requestAnimationFrame(resolve));
  await new Promise(resolve => doc.defaultView.requestAnimationFrame(resolve));
}
