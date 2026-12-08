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
        className="flex max-h-[92dvh] w-full max-w-lg flex-col gap-3 overflow-y-auto rounded-2xl border border-zinc-800 bg-zinc-900 p-4"
      >
        <div className="flex items-start justify-between gap-3">
          <div>
            <h2 className="text-lg font-semibold">Zona corporal</h2>
            <p className="mt-1 text-xs text-zinc-500">
              Elegí dónde está la zona fotografiada.
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Cerrar"
            className="rounded-lg border border-zinc-700 p-1.5 text-zinc-300 transition hover:border-zinc-500 hover:text-zinc-100"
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
                ? "border-emerald-600 bg-emerald-500/10 text-emerald-300"
                : "border-zinc-800 text-zinc-400 hover:border-zinc-700"
            }`}
          >
            Anterior
          </button>
          <button
            type="button"
            onClick={() => setView("post")}
            className={`flex-1 rounded-lg border px-3 py-2 text-sm transition ${
              view === "post"
                ? "border-emerald-600 bg-emerald-500/10 text-emerald-300"
                : "border-zinc-800 text-zinc-400 hover:border-zinc-700"
            }`}
          >
            Posterior
          </button>
        </div>

        <div className="rounded-xl border border-zinc-800 bg-zinc-950/60 p-2">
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
                    fill={active ? "#10b981" : "#3f3f46"}
                    stroke={active ? "#34d399" : "transparent"}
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

        <div className="flex items-center gap-2 rounded-lg border border-zinc-800 bg-zinc-950/60 px-3 py-2 text-sm">
          <MapPin className="h-4 w-4 shrink-0 text-emerald-400" />
          <span className={choice ? "text-zinc-200" : "text-zinc-500"}>
            {choice ?? "Sin zona seleccionada"}
          </span>
        </div>

        {error && (
          <p className="rounded-lg border border-red-900/60 bg-red-950/40 px-3 py-2 text-xs text-red-200">
            {error}
          </p>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2">
          <button
            type="button"
            onClick={() => setChoice(null)}
            disabled={saving || !choice}
            className="rounded-lg border border-zinc-800 px-3 py-2 text-sm text-zinc-300 transition hover:border-zinc-700 hover:text-zinc-100 disabled:opacity-50"
          >
            Quitar zona
          </button>
          <button
            type="button"
            onClick={() => void confirm()}
            disabled={saving}
            className="inline-flex items-center gap-2 rounded-lg bg-emerald-500 px-4 py-2 text-sm font-medium text-zinc-950 transition hover:bg-emerald-400 disabled:opacity-50"
          >
            <Check className="h-4 w-4" />
            {saving ? "Guardando…" : "Aplicar"}
          </button>
        </div>
      </div>
    </div>
  );
}
