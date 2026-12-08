import { useEffect, useRef, useState, type MouseEvent, type PointerEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Maximize2, X, ZoomIn, ZoomOut } from "lucide-react";

type PhotoLightboxProps = {
  hash: string;
  alt: string;
  onClose: () => void;
};

const MIN_ZOOM = 1;
const MAX_ZOOM = 5;
const ZOOM_STEP = 1.4;

function clampZoom(value: number): number {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, value));
}

function pointerDistance(points: Map<number, { x: number; y: number }>): number {
  const [first, second] = [...points.values()];
  if (!first || !second) return 0;
  return Math.hypot(second.x - first.x, second.y - first.y);
}

export function PhotoLightbox({ hash, alt, onClose }: PhotoLightboxProps) {
  const [src, setSrc] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [zoom, setZoom] = useState(1);
  const [offset, setOffset] = useState({ x: 0, y: 0 });
  const [dragging, setDragging] = useState(false);

  const areaRef = useRef<HTMLDivElement>(null);
  const zoomRef = useRef(1);
  const offsetRef = useRef({ x: 0, y: 0 });
  const pointersRef = useRef(new Map<number, { x: number; y: number }>());
  const dragRef = useRef<{ x: number; y: number; offsetX: number; offsetY: number } | null>(null);
  const pinchRef = useRef<{ distance: number; zoom: number } | null>(null);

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
    // Cada foto empieza sin zoom ni desplazamiento.
    resetView();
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

  useEffect(() => {
    const area = areaRef.current;
    if (!area) return;
    const element: HTMLDivElement = area;

    function onWheel(event: WheelEvent) {
      event.preventDefault();
      const rect = element.getBoundingClientRect();
      const anchorX = event.clientX - (rect.left + rect.width / 2);
      const anchorY = event.clientY - (rect.top + rect.height / 2);
      const factor = Math.exp(-event.deltaY * 0.0015);
      updateZoom(zoomRef.current * factor, anchorX, anchorY);
    }

    area.addEventListener("wheel", onWheel, { passive: false });
    return () => area.removeEventListener("wheel", onWheel);
  }, []);

  function resetView() {
    zoomRef.current = 1;
    offsetRef.current = { x: 0, y: 0 };
    setZoom(1);
    setOffset({ x: 0, y: 0 });
  }

  function updateZoom(nextValue: number, anchorX = 0, anchorY = 0) {
    const next = clampZoom(nextValue);
    const previous = zoomRef.current;
    const previousOffset = offsetRef.current;
    const ratio = next / previous;
    const nextOffset =
      next === MIN_ZOOM
        ? { x: 0, y: 0 }
        : {
            x: anchorX - (anchorX - previousOffset.x) * ratio,
            y: anchorY - (anchorY - previousOffset.y) * ratio,
          };

    zoomRef.current = next;
    offsetRef.current = nextOffset;
    setZoom(next);
    setOffset(nextOffset);
  }

  function panTo(x: number, y: number) {
    offsetRef.current = { x, y };
    setOffset({ x, y });
  }

  function onPointerDown(event: PointerEvent<HTMLDivElement>) {
    if (event.pointerType === "mouse" && event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    pointersRef.current.set(event.pointerId, { x: event.clientX, y: event.clientY });

    if (pointersRef.current.size === 1) {
      dragRef.current = {
        x: event.clientX,
        y: event.clientY,
        offsetX: offsetRef.current.x,
        offsetY: offsetRef.current.y,
      };
      setDragging(zoomRef.current > MIN_ZOOM);
    } else if (pointersRef.current.size === 2) {
      dragRef.current = null;
      pinchRef.current = {
        distance: pointerDistance(pointersRef.current),
        zoom: zoomRef.current,
      };
      setDragging(false);
    }
  }

  function onPointerMove(event: PointerEvent<HTMLDivElement>) {
    if (!pointersRef.current.has(event.pointerId)) return;
    pointersRef.current.set(event.pointerId, { x: event.clientX, y: event.clientY });

    if (pointersRef.current.size >= 2 && pinchRef.current) {
      const distance = pointerDistance(pointersRef.current);
      if (distance > 0 && pinchRef.current.distance > 0) {
        updateZoom((pinchRef.current.zoom * distance) / pinchRef.current.distance);
      }
      return;
    }

    const drag = dragRef.current;
    if (!drag || zoomRef.current === MIN_ZOOM) return;
    panTo(drag.offsetX + event.clientX - drag.x, drag.offsetY + event.clientY - drag.y);
  }

  function onPointerEnd(event: PointerEvent<HTMLDivElement>) {
    pointersRef.current.delete(event.pointerId);

    if (pointersRef.current.size === 2) {
      pinchRef.current = {
        distance: pointerDistance(pointersRef.current),
        zoom: zoomRef.current,
      };
    } else if (pointersRef.current.size === 1) {
      const [remaining] = [...pointersRef.current.values()];
      dragRef.current = {
        x: remaining.x,
        y: remaining.y,
        offsetX: offsetRef.current.x,
        offsetY: offsetRef.current.y,
      };
    } else {
      pinchRef.current = null;
      dragRef.current = null;
      setDragging(false);
    }
  }

  function onDoubleClick(event: MouseEvent<HTMLDivElement>) {
    if (zoomRef.current > MIN_ZOOM) {
      resetView();
      return;
    }
    const rect = areaRef.current?.getBoundingClientRect();
    if (!rect) return;
    updateZoom(
      2.5,
      event.clientX - (rect.left + rect.width / 2),
      event.clientY - (rect.top + rect.height / 2),
    );
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={alt}
      onClick={onClose}
      className="dark-surface fixed inset-0 z-50 flex flex-col gap-3 bg-black/90 px-4 pt-safe-capture pb-safe-capture backdrop-blur-sm"
    >
      <div
        className="flex items-center justify-between gap-3 text-sm text-fg"
        onClick={(event) => event.stopPropagation()}
      >
        <span className="min-w-0 flex-1 truncate">{alt}</span>
        <div className="flex shrink-0 items-center gap-1">
          <button
            type="button"
            onClick={() => updateZoom(zoomRef.current / ZOOM_STEP)}
            disabled={zoom <= MIN_ZOOM}
            aria-label="Alejar"
            className="rounded-lg border border-line-strong p-1.5 text-fg transition hover:border-line-strong hover:text-fg disabled:opacity-40"
          >
            <ZoomOut className="h-5 w-5" />
          </button>
          <span className="w-12 text-center text-xs tabular-nums text-fg-muted">
            {Math.round(zoom * 100)}%
          </span>
          <button
            type="button"
            onClick={() => updateZoom(zoomRef.current * ZOOM_STEP)}
            disabled={zoom >= MAX_ZOOM}
            aria-label="Acercar"
            className="rounded-lg border border-line-strong p-1.5 text-fg transition hover:border-line-strong hover:text-fg disabled:opacity-40"
          >
            <ZoomIn className="h-5 w-5" />
          </button>
          <button
            type="button"
            onClick={resetView}
            disabled={zoom <= MIN_ZOOM && offset.x === 0 && offset.y === 0}
            aria-label="Restablecer zoom"
            className="rounded-lg border border-line-strong p-1.5 text-fg transition hover:border-line-strong hover:text-fg disabled:opacity-40"
          >
            <Maximize2 className="h-5 w-5" />
          </button>
          <button
            type="button"
            onClick={onClose}
            aria-label="Cerrar imagen"
            className="rounded-lg border border-line-strong p-1.5 text-fg transition hover:border-line-strong hover:text-fg"
          >
            <X className="h-5 w-5" />
          </button>
        </div>
      </div>

      <div
        ref={areaRef}
        className="relative flex flex-1 touch-none items-center justify-center overflow-hidden select-none"
        style={{ cursor: zoom > MIN_ZOOM ? (dragging ? "grabbing" : "grab") : "zoom-in" }}
        onClick={(event) => event.stopPropagation()}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerEnd}
        onPointerCancel={onPointerEnd}
        onPointerLeave={onPointerEnd}
        onDoubleClick={onDoubleClick}
      >
        {error ? (
          <p className="max-w-md text-center text-sm text-danger">
            No se pudo abrir la foto clínica: {error}
          </p>
        ) : src ? (
          <img
            src={src}
            alt={alt}
            draggable={false}
            className="max-h-full max-w-full rounded-xl object-contain will-change-transform"
            style={{
              transform: `translate(${offset.x}px, ${offset.y}px) scale(${zoom})`,
            }}
          />
        ) : (
          <p className="text-sm text-fg-muted">Descargando foto clínica…</p>
        )}
      </div>

      <p className="text-center text-[11px] text-fg-subtle">
        Rueda, pellizco o botones para el zoom digital; el zoom no agrega detalle
        que la foto no tenga.
      </p>
    </div>
  );
}
