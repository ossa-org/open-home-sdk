(() => {
  const root = document.documentElement;
  const schemes = { light: "light", dark: "dark", system: "light dark" };

  const take = (home) => {
    if (home?.openHome !== 1) {
      return;
    }
    root.style.colorScheme = schemes[home.mode] ?? schemes.system;
    for (const name of Object.keys(home.light ?? {})) {
      if (/^[a-z]+$/.test(name) && home.dark?.[name]) {
        root.style.setProperty(`--${name}`, `light-dark(${home.light[name]}, ${home.dark[name]})`);
      }
    }
    if (home.language) {
      root.lang = home.language;
    }
    window.openHome = home;
    window.dispatchEvent(new CustomEvent("open-home", { detail: home }));
  };

  if (window.parent === window) {
    return;
  }
  window.addEventListener("message", ({ source, data }) => source === window.parent && take(data));
  try {
    take(JSON.parse(window.name));
  } catch {
    window.openHome = undefined;
  }
})();
