import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { X } from "lucide-react";

type PhotoLightboxProps = {
  hash: string;
  alt: string;
  onClose: () => void;
};

export function PhotoLightbox({ hash, alt, onClose }: PhotoLightboxProps) {
  const [src, setSrc] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    let url: string | null = null;

    setSrc(null);
    setError(null);

    invoke<ArrayBuffer>("read_clinical", { hash })
      .then((bytes) => {
        if (!active) return;
        url = URL.createObjectURL(new Blob([bytes], { type: "image/webp" }));
        setSrc(url);
      })
      .catch((cause) => {
        if (active) setError(String(cause));
      });

    return () => {
      active = false;
      if (url) URL.revokeObjectURL(url);
    };
  }, [hash]);

  useEffect(() => {
    const previous = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    return () => {
      document.body.style.overflow = previous;
    };
  }, []);

  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if (event.key === "Escape") onClose();
    }

    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={alt}
      onClick={onClose}
      className="dark-surface fixed inset-0 z-50 flex flex-col gap-3 bg-black/90 px-4 pt-safe-capture pb-safe-capture backdrop-blur-sm"
    >
      <div className="flex items-center justify-between gap-4 text-sm text-fg">
        <span className="truncate">{alt}</span>
        <button
          type="button"
          onClick={onClose}
          aria-label="Cerrar imagen"
          className="rounded-lg border border-line-strong p-1.5 text-fg transition hover:border-line-strong hover:text-fg"
        >
          <X className="h-5 w-5" />
        </button>
      </div>

      <div
        className="flex flex-1 items-center justify-center overflow-hidden"
        onClick={(event) => event.stopPropagation()}
      >
        {error ? (
          <p className="max-w-md text-center text-sm text-danger">
            No se pudo abrir la foto clínica: {error}
          </p>
        ) : src ? (
          <img
            src={src}
            alt={alt}
            className="max-h-full max-w-full rounded-xl object-contain"
          />
        ) : (
          <p className="text-sm text-fg-muted">Descargando foto clínica…</p>
        )}
      </div>

      <p className="text-center text-[11px] text-fg-subtle">
        Clic fuera de la foto o Escape para cerrar.
      </p>
    </div>
  );
}
