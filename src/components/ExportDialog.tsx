import { Archive, Download, PackageOpen, X } from "lucide-react";

type ExportDialogProps = {
  busy: boolean;
  onClose: () => void;
  onExport: (kind: "full" | "inc") => void;
};

export function ExportDialog({ busy, onClose, onExport }: ExportDialogProps) {
  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Exportar bóveda"
      onClick={onClose}
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-4 backdrop-blur-sm"
    >
      <div
        onClick={(event) => event.stopPropagation()}
        className="flex max-h-[90dvh] w-full max-w-md flex-col gap-3 overflow-y-auto rounded-2xl border border-line bg-surface p-5"
      >
        <div className="flex items-start justify-between gap-3">
          <div>
            <h2 className="text-lg font-semibold">Exportar bóveda</h2>
            <p className="mt-1 text-sm text-fg-muted">
              Elegí qué paquete querés generar.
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

        <button
          type="button"
          onClick={() => onExport("full")}
          disabled={busy}
          className="flex items-start gap-3 rounded-xl border border-line bg-elevated p-4 text-left transition hover:border-accent/50 disabled:opacity-50"
        >
          <Archive className="mt-0.5 h-5 w-5 shrink-0 text-accent-soft" />
          <span>
            <span className="block text-sm font-medium text-fg">
              Paquete completo
            </span>
            <span className="mt-1 block text-xs leading-relaxed text-fg-subtle">
              Incluye claves, bóveda y todas las fotos presentes. Sirve para
              restaurar en un equipo nuevo.
            </span>
          </span>
        </button>

        <button
          type="button"
          onClick={() => onExport("inc")}
          disabled={busy}
          className="flex items-start gap-3 rounded-xl border border-line bg-elevated p-4 text-left transition hover:border-accent/50 disabled:opacity-50"
        >
          <PackageOpen className="mt-0.5 h-5 w-5 shrink-0 text-accent-soft" />
          <span>
            <span className="block text-sm font-medium text-fg">
              Paquete incremental
            </span>
            <span className="mt-1 block text-xs leading-relaxed text-fg-subtle">
              Incluye la bóveda y solo las fotos que todavía no salieron de este
              dispositivo. Requiere una bóveda existente en el otro equipo.
            </span>
          </span>
        </button>

        <div className="mt-1 flex items-center gap-2 text-[11px] text-fg-subtle">
          <Download className="h-3.5 w-3.5" />
          El paquete contiene la bóveda cifrada; guardalo en un lugar seguro.
        </div>
      </div>
    </div>
  );
}
