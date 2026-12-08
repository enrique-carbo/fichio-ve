// Selector inspirado en hugobonifay/body-map (MIT).
// https://github.com/hugobonifay/body-map
import { useMemo, useState } from "react";
import { Check, MapPin, X } from "lucide-react";

import { getBodyParts } from "../lib/bodyMap/bodyParts";

type BodyPart = {
  face: "ant" | "post";
  name: string;
  id: number;
  d: string;
};

type BodyMapPickerProps = {
  selected: string | null;
  onClose: () => void;
  onConfirm: (zone: string | null) => Promise<void>;
};

export function BodyMapPicker({
  selected,
  onClose,
  onConfirm,
}: BodyMapPickerProps) {
  const parts = useMemo(() => getBodyParts("es") as BodyPart[], []);
  const initialView =
    parts.find((part) => part.name === selected)?.face ?? "ant";
  const [view, setView] = useState<"ant" | "post">(initialView);
  const [choice, setChoice] = useState<string | null>(selected);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const visibleParts = parts.filter((part) => part.face === view);

  async function confirm() {
    if (saving) return;
    setSaving(true);
    setError(null);
    try {
      await onConfirm(choice);
      onClose();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Zona corporal"
      onClick={onClose}
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-4 backdrop-blur-sm"
    >
      <div
        onClick={(event) => event.stopPropagation()}
        className="flex max-h-[92dvh] w-full max-w-lg flex-col gap-3 overflow-y-auto rounded-2xl border border-line bg-surface p-4"
      >
        <div className="flex items-start justify-between gap-3">
          <div>
            <h2 className="text-lg font-semibold">Zona corporal</h2>
            <p className="mt-1 text-xs text-fg-subtle">
              Elegí dónde está la zona fotografiada.
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Cerrar"
            className="rounded-lg border border-line-strong p-1.5 text-fg transition hover:border-line-strong hover:text-fg"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex gap-2">
          <button
            type="button"
            onClick={() => setView("ant")}
            className={`flex-1 rounded-lg border px-3 py-2 text-sm transition ${
              view === "ant"
                ? "border-accent/60 bg-accent/10 text-accent-soft"
                : "border-line text-fg-muted hover:border-line-strong"
            }`}
          >
            Anterior
          </button>
          <button
            type="button"
            onClick={() => setView("post")}
            className={`flex-1 rounded-lg border px-3 py-2 text-sm transition ${
              view === "post"
                ? "border-accent/60 bg-accent/10 text-accent-soft"
                : "border-line text-fg-muted hover:border-line-strong"
            }`}
          >
            Posterior
          </button>
        </div>

        <div className="rounded-xl border border-line bg-elevated p-2">
          <svg
            xmlns="http://www.w3.org/2000/svg"
            viewBox="0 0 375.42 832.97"
            className="mx-auto h-[70vh] w-auto max-w-full"
          >
            <g>
              {visibleParts.map((part) => {
                const active = choice === part.name;
                return (
                  <path
                    key={`${part.face}-${part.id}`}
                    d={part.d}
                    fill={active ? "var(--f-map-active)" : "var(--f-map-idle)"}
                    stroke={active ? "var(--f-map-active-stroke)" : "transparent"}
                    strokeWidth={1}
                    className="cursor-pointer transition-[fill]"
                    onClick={() => setChoice(part.name)}
                  >
                    <title>{part.name}</title>
                  </path>
                );
              })}
            </g>
          </svg>
        </div>

        <div className="flex items-center gap-2 rounded-lg border border-line bg-elevated px-3 py-2 text-sm">
          <MapPin className="h-4 w-4 shrink-0 text-accent-soft" />
          <span className={choice ? "text-fg" : "text-fg-subtle"}>
            {choice ?? "Sin zona seleccionada"}
          </span>
        </div>

        {error && (
          <p className="rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-xs text-danger">
            {error}
          </p>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2">
          <button
            type="button"
            onClick={() => setChoice(null)}
            disabled={saving || !choice}
            className="rounded-lg border border-line px-3 py-2 text-sm text-fg transition hover:border-line-strong hover:text-fg disabled:opacity-50"
          >
            Quitar zona
          </button>
          <button
            type="button"
            onClick={() => void confirm()}
            disabled={saving}
            className="inline-flex items-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-medium text-on-accent transition hover:bg-accent-hover disabled:opacity-50"
          >
            <Check className="h-4 w-4" />
            {saving ? "Guardando…" : "Aplicar"}
          </button>
        </div>
      </div>
    </div>
  );
}
