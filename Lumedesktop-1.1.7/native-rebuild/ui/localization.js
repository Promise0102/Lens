import {Converter} from './vendor/opencc-js.js';

let language = "zh-CN";
// Building the conversion trie is expensive. Keep it only while the UI
// actually needs Traditional Chinese; other views still use the sync t() API.
let convertTraditional;
const traditionalCache = new Map();

export function localizeChinese(value, locale = language) {
  if (locale !== "zh-TW" || typeof value !== "string" || !value) return value;
  if (traditionalCache.has(value)) return traditionalCache.get(value);
  convertTraditional ??= Converter({from:"cn",to:"tw"});
  const converted = convertTraditional(value);
  if (traditionalCache.size >= 512) traditionalCache.delete(traditionalCache.keys().next().value);
  traditionalCache.set(value, converted);
  return converted;
}

// Static string tables must not initialize the converter on first import.
export function addTraditionalLabels(labels) {
  Object.defineProperty(labels, 'zh-TW', {
    configurable:true,
    get() {
      const translated=Object.fromEntries(Object.entries(this['zh-CN']).map(([key,value])=>
        [key,localizeChinese(value,'zh-TW')]));
      Object.defineProperty(this,'zh-TW',{value:translated});
      return translated;
    },
  });
}

// Persistence and rendering belong to the caller; only explicit UI copy is translated.
export function setLanguage(value) {
  language = value === "en" || value === "zh-TW" ? value : "zh-CN";
  if (language !== "zh-TW") {
    convertTraditional = undefined;
    traditionalCache.clear();
  }
  return language;
}

export function getLanguage() {
  return language;
}

export function t(chinese, english = chinese) {
  return language === "en" ? english : localizeChinese(chinese);
}
