import { ArrowLeft } from "lucide-react";

import type { PatientDetail } from "../types";
import { SessionCard } from "./SessionCard";

type PatientDetailViewProps = {
  detail: PatientDetail;
  busy: boolean;
  showArchived: boolean;
  onBack: () => void;
  onToggleArchived: (value: boolean) => void;
  onToggleArchive: (sessionId: string, archived: boolean) => Promise<void>;
  onAddNote: (sessionId: string, text: string) => Promise<boolean>;
  onAddPhotos: (sessionId: string) => Promise<void>;
  onCapturePhotos?: (sessionId: string) => void;
  onResolveConflict: (sessionId: string, revisionId: string) => Promise<boolean>;
  onEditBodyZone: (
    sessionId: string,
    hash: string,
    current: string | null,
  ) => void;
};

export function PatientDetailView({
  detail,
  busy,
  showArchived,
  onBack,
  onToggleArchived,
  onToggleArchive,
  onAddNote,
  onAddPhotos,
  onCapturePhotos,
  onResolveConflict,
  onEditBodyZone,
}: PatientDetailViewProps) {
  const { patient, sessions } = detail;

  return (
    <section className="flex flex-col gap-4">
      <button
        type="button"
        onClick={onBack}
        className="inline-flex items-center gap-2 self-start text-sm text-zinc-400 transition hover:text-zinc-100"
      >
        <ArrowLeft className="h-4 w-4" />
        Directorio
      </button>

      <div className="rounded-2xl border border-zinc-800 bg-zinc-900/60 p-6">
        <h2 className="text-xl font-semibold">
          {patient.fullName || patient.code}
        </h2>
        <p className="mt-1 text-sm text-zinc-400">
          {patient.code}
          {patient.externalId ? ` · ${patient.externalId}` : ""}
        </p>
        <p className="mt-1 text-xs text-zinc-500">
          {patient.sessions} {patient.sessions === 1 ? "sesión" : "sesiones"} ·{" "}
          {patient.photos} {patient.photos === 1 ? "foto" : "fotos"}
        </p>

        {patient.tags.length > 0 && (
          <div className="mt-3 flex flex-wrap gap-2">
            {patient.tags.map((tag) => (
              <span
                key={tag}
                className="rounded-full border border-zinc-700 px-2 py-0.5 text-[11px] text-zinc-400"
              >
                {tag}
              </span>
            ))}
          </div>
        )}

        <label className="mt-4 inline-flex items-center gap-2 text-xs text-zinc-400">
          <input
            type="checkbox"
            checked={showArchived}
            onChange={(event) => onToggleArchived(event.currentTarget.checked)}
            className="h-4 w-4 accent-emerald-500"
          />
          Mostrar archivados
        </label>
      </div>

      {sessions.length === 0 ? (
        <div className="rounded-2xl border border-zinc-800 bg-zinc-900/60 p-8 text-center text-sm text-zinc-500">
          {showArchived
            ? "No hay sesiones para este paciente."
            : "No hay sesiones activas. Activá “Mostrar archivados” para ver las archivadas."}
        </div>
      ) : (
        sessions.map((session) => (
          <SessionCard
            key={session.id}
            session={session}
            busy={busy}
            onAddNote={onAddNote}
            onAddPhotos={onAddPhotos}
            onCapturePhotos={onCapturePhotos}
            onResolveConflict={onResolveConflict}
            onEditBodyZone={onEditBodyZone}
            onToggleArchive={onToggleArchive}
          />
        ))
      )}
    </section>
  );
}
