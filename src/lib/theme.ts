import { useEffect, useState } from "react";

export type Theme = "light" | "dark";

/** Preferencia no clínica: solo recuerda el tema elegido en este dispositivo. */
const STORAGE_KEY = "fichio-theme";

function systemTheme(): Theme {
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

function readPreference(): Theme | null {
  try {
    const value = window.localStorage.getItem(STORAGE_KEY);
    return value === "light" || value === "dark" ? value : null;
  } catch {
    return null;
  }
}

function syncDocument(theme: Theme) {
  document.documentElement.dataset.theme = theme;
  document
    .querySelector('meta[name="theme-color"]')
    ?.setAttribute("content", theme === "dark" ? "#0a1020" : "#f3f6fc");
}

export function useTheme() {
  const [preference, setPreference] = useState<Theme | null>(readPreference);
  const [system, setSystem] = useState<Theme>(systemTheme);
  const theme = preference ?? system;

  useEffect(() => {
    const query = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = (event: MediaQueryListEvent) => {
      setSystem(event.matches ? "dark" : "light");
    };
    query.addEventListener("change", onChange);
    return () => query.removeEventListener("change", onChange);
  }, []);

  useEffect(() => {
    syncDocument(theme);
    if (!preference) return;
    try {
      window.localStorage.setItem(STORAGE_KEY, preference);
    } catch {
      // Si el almacenamiento no está disponible, el tema igual cambia en esta sesión.
    }
  }, [theme, preference]);

  function toggle() {
    setPreference(theme === "dark" ? "light" : "dark");
  }

  return { theme, toggle };
}
