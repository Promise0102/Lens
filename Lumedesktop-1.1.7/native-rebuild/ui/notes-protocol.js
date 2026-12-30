// Shared wire validation without importing the standalone notes editor.
export const MAX_NOTES = 500;
export const MAX_BODY_BYTES = 1000000;
export const MAX_TITLE_BYTES = 600;
export const idPattern = /^[a-z0-9-]{1,64}$/;
const own = (value, key) => Object.prototype.hasOwnProperty.call(value, key);
const exact = (value, keys) =>
  !!value && typeof value === "object" && !Array.isArray(value) &&
  Object.keys(value).length === keys.length && keys.every((key) => own(value, key));
const stamp = (value) => Number.isSafeInteger(value) && value >= 0 && value <= 253402300799999;
const text = (value, max) => typeof value === "string" && value.length <= max;

export function validNotesCommand(action, fields = {}) {
  if (["snapshot", "create", "createDesktop", "openWindow", "closeReady"].includes(action)) return exact(fields, []);
  if (action === "open" || action === "delete") return exact(fields, ["id"]) && idPattern.test(fields.id);
  if (action === "pin") return exact(fields, ["id", "value"]) && idPattern.test(fields.id) && typeof fields.value === "boolean";
  if (action === "setEnabled" || action === "setActive") return exact(fields, ["value"]) && typeof fields.value === "boolean";
  if (action === "save")
    return exact(fields, ["id", "title", "part", "index", "count", ...(own(fields, "baseUpdatedAt") ? ["baseUpdatedAt"] : [])]) &&
      (!own(fields, "baseUpdatedAt") || stamp(fields.baseUpdatedAt)) && idPattern.test(fields.id) &&
      text(fields.title, MAX_TITLE_BYTES) && !/[\r\n]/.test(fields.title) && text(fields.part, 4000) &&
      Number.isInteger(fields.count) && fields.count >= 1 && fields.count <= 2000 &&
      Number.isInteger(fields.index) && fields.index >= 0 && fields.index < fields.count;
  return false;
}
const validSummary = (note) =>
  exact(note, ["id", "title", "preview", "createdAt", "updatedAt", "chars", "bytes"]) &&
  idPattern.test(note.id) && text(note.title, MAX_TITLE_BYTES) && text(note.preview, 400) &&
  stamp(note.createdAt) && stamp(note.updatedAt) &&
  Number.isSafeInteger(note.chars) && note.chars >= 0 && Number.isSafeInteger(note.bytes) &&
  note.bytes >= 0 && note.bytes <= MAX_BODY_BYTES;
export function validNotesMessage(m) {
  if (m?.type === "notes-state")
    return exact(m, ["version", "type", "enabled", "running", "windowOpen", "locked", "material", "loadStatus", "error",
      "pinnedId", "notes", "result", "savedId", "saved", ...(own(m, "desktopIds") ? ["desktopIds"] : [])]) &&
      (!own(m, "desktopIds") || (Array.isArray(m.desktopIds) && m.desktopIds.length <= MAX_NOTES &&
        new Set(m.desktopIds).size === m.desktopIds.length && m.desktopIds.every(id => idPattern.test(id)))) &&
      ["enabled", "running", "windowOpen", "locked", "saved"].every((key) => typeof m[key] === "boolean") &&
      ["liquid-glass", "frosted-glass"].includes(m.material) &&
      ["not-restored", "fresh", "loaded", "failed"].includes(m.loadStatus) &&
      ["", "load", "save", "runtime", "limit", "invalid", "not-found", "conflict"].includes(m.error) &&
      (m.pinnedId === "" || idPattern.test(m.pinnedId)) && (m.savedId === "" || idPattern.test(m.savedId)) &&
      ["snapshot", "applied", "saved"].includes(m.result) &&
      Array.isArray(m.notes) && m.notes.length <= MAX_NOTES && m.notes.every(validSummary);
  if (m?.type === "notes-note" || m?.type === "notes-update")
    return exact(m, ["version", "type", "id", "title", "body", "createdAt", "updatedAt"]) &&
      idPattern.test(m.id) && text(m.title, MAX_TITLE_BYTES) && text(m.body, MAX_BODY_BYTES) &&
      stamp(m.createdAt) && stamp(m.updatedAt);
  if (m?.type === "notes-close") return exact(m, ["version", "type"]);
  if (m?.type === "notes-chunk")
    return exact(m, ["version", "type", "id", "index"]) && idPattern.test(m.id) &&
      Number.isInteger(m.index) && m.index >= 0 && m.index < 2000;
  return false;
}

