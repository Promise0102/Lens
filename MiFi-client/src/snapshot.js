// Only the app's own router document may supply the active session. A null
// result means Vue is still starting, an empty result means sign-in is required.
// Nothing here reads the password field or the remember-password preference.
((origin) => {
  if (window !== top || location.origin !== origin || !/^https?:$/.test(location.protocol)) return null;
  if (!document.querySelector('#app main > header h2') ||
      !document.querySelector('#app aside nav > button')) return null;
  if (document.querySelector('#app > div > .fixed[class*="z-[100]"], #app > div > .fixed[class*="z-[110]"], #app main .max-w-2xl option[value="__custom__"]')) return '';
  try { return localStorage.getItem('auth_token') || ''; }
  catch { return ''; }
})
