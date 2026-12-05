import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ImageOff } from "lucide-react";

type ThumbnailProps = {
  hash: string;
  hasThumbnail: boolean;
  hasClinical: boolean;
  alt: string;
  className?: string;
  onOpen?: (hash: string) => void;
};

export function Thumbnail({
  hash,
  hasThumbnail,
  hasClinical,
  alt,
  className,
  onOpen,
}: ThumbnailProps) {
  const [src, setSrc] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const size = className ?? "h-24 w-24";

  useEffect(() => {
    setSrc(null);
    setFailed(false);
    if (!hasThumbnail) return;

    let active = true;
    let url: string | null = null;

    invoke<ArrayBuffer>("read_thumbnail", { hash })
      .then((bytes) => {
        if (!active) return;
        url = URL.createObjectURL(new Blob([bytes], { type: "image/webp" }));
        setSrc(url);
      })
      .catch(() => {
        if (active) setFailed(true);
      });

    return () => {
      active = false;
      if (url) URL.revokeObjectURL(url);
    };
  }, [hash, hasThumbnail]);

  const frame = `relative block overflow-hidden rounded-lg border border-zinc-800 bg-zinc-950 ${size}`;

  let body;
  if (!hasThumbnail) {
    body = (
      <span className="flex h-full w-full items-center justify-center text-zinc-600">
        <ImageOff className="h-5 w-5" />
      </span>
    );
  } else if (failed) {
    body = (
      <span className="flex h-full w-full items-center justify-center text-center text-[10px] text-zinc-600">
        No se pudo cargar
      </span>
    );
  } else if (!src) {
    body = (
      <span className="flex h-full w-full items-center justify-center text-[10px] text-zinc-600">
        Cargando…
      </span>
    );
  } else {
    body = (
      <>
        <img src={src} alt={alt} className="h-full w-full object-cover" />
        {!hasClinical && (
          <span className="absolute inset-x-0 bottom-0 bg-black/75 px-1 py-0.5 text-center text-[10px] text-amber-300">
            Sin imagen
          </span>
        )}
      </>
    );
  }

  if (onOpen && hasClinical) {
    return (
      <button
        type="button"
        onClick={() => onOpen(hash)}
        aria-label={`Ampliar ${alt}`}
        title="Ver en grande"
        className={`${frame} cursor-zoom-in outline-none transition hover:border-zinc-600 focus-visible:ring-2 focus-visible:ring-emerald-500/60`}
      >
        {body}
      </button>
    );
  }

  return <div className={frame}>{body}</div>;
}
