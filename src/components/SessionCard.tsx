import { useState, type FormEvent } from "react";
import {
  AlertTriangle,
  Archive,
  ArchiveRestore,
  CalendarDays,
  Camera,
  ImagePlus,
  MapPin,
} from "lucide-react";

import { formatDate, formatDateTime } from "../lib/format";
import type { SessionSummary } from "../types";
import { PhotoLightbox } from "./PhotoLightbox";
import { Thumbnail } from "./Thumbnail";

type SessionCardProps = {
  session: SessionSummary;
  busy: boolean;
  onAddNote: (sessionId: string, text: string) => Promise<boolean>;
  onAddPhotos: (sessionId: string) => Promise<void>;
  onCapturePhotos?: (sessionId: string) => void;
  onResolveConflict: (sessionId: string, revisionId: string) => Promise<boolean>;
  onEditBodyZone: (
    sessionId: string,
    hash: string,
    current: string | null,
  ) => void;
  onToggleArchive: (sessionId: string, archived: boolean) => Promise<void>;
};

export function SessionCard({
  session,
  busy,
  onAddNote,
  onAddPhotos,
  onCapturePhotos,
  onResolveConflict,
  onEditBodyZone,
  onToggleArchive,
}: SessionCardProps) {
  const [draft, setDraft] = useState("");
  const [saving, setSaving] = useState(false);
  const [viewer, setViewer] = useState<{ hash: string; alt: string } | null>(
    null,
  );
  const disabled = busy || saving;
  const history = session.revisions.filter((revision) => !revision.isCurrent);
  const revisionsById = new Map(
    session.revisions.map((revision) => [revision.id, revision]),
  );

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const text = draft.trim();
    if (!text || disabled) return;

    setSaving(true);
    const saved = await onAddNote(session.id, text);
    setSaving(false);
    if (saved) setDraft("");
  }

  return (
    <article className="rounded-2xl border border-zinc-800 bg-zinc-900/60 p-5">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 text-sm text-zinc-300">
          <CalendarDays className="h-4 w-4 text-zinc-500" />
          {formatDate(session.date)}
        </div>
        <div className="flex items-center gap-2">
          {session.conflict && (
            <span
              title="Hay dos versiones de esta evolución"
              className="inline-flex items-center gap-1 rounded-full border border-amber-900/60 bg-amber-950/30 px-2 py-0.5 text-[11px] text-amber-300"
            >
              <AlertTriangle className="h-3 w-3" />
              Conflicto
            </span>
          )}
          {session.deleted && (
            <span className="inline-flex items-center gap-1 rounded-full border border-amber-900/60 bg-amber-950/30 px-2 py-0.5 text-[11px] text-amber-300">
              <Archive className="h-3 w-3" />
              Archivada
            </span>
          )}
          <button
            type="button"
            onClick={() => void onToggleArchive(session.id, !session.deleted)}
            disabled={busy}
            title={
              session.deleted
                ? undefined
                : "Se conserva en el historial clínico"
            }
            className="inline-flex items-center gap-1 rounded-lg border border-zinc-800 px-2.5 py-1 text-[11px] text-zinc-400 transition hover:border-zinc-700 hover:text-zinc-100 disabled:opacity-50"
          >
            {session.deleted ? (
              <ArchiveRestore className="h-3.5 w-3.5" />
            ) : (
              <Archive className="h-3.5 w-3.5" />
            )}
            {session.deleted ? "Desarchivar" : "Archivar"}
          </button>
        </div>
      </header>

      {session.note ? (
        <div className="mt-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-[11px] uppercase tracking-wide text-zinc-500">
              Evolución vigente
            </span>
            {history.length > 0 && (
              <span className="text-[11px] text-zinc-500">
                {history.length}{" "}
                {history.length === 1
                  ? "versión anterior conservada"
                  : "versiones anteriores conservadas"}
              </span>
            )}
          </div>
          <p className="mt-1 whitespace-pre-wrap text-sm text-zinc-200">
            {session.note}
          </p>
        </div>
      ) : (
        <p className="mt-3 text-sm text-zinc-600">Sin evolución registrada.</p>
      )}

      {session.conflicts.length > 0 && (
        <div className="mt-3 rounded-xl border border-amber-900/60 bg-amber-950/20 p-3">
          <div className="flex items-center gap-2 text-xs font-medium text-amber-300">
            <AlertTriangle className="h-4 w-4" />
            Conflicto de evolución
          </div>
          <p className="mt-1 text-xs leading-relaxed text-zinc-400">
            Elegí la versión que querés conservar. Se agrega una revisión nueva y
            las anteriores no se borran.
          </p>

          <div className="mt-3 flex flex-col gap-3">
            {session.conflicts.map((conflict, index) => (
              <div
                key={conflict.parentId ?? `root-${index}`}
                className="flex flex-col gap-2"
              >
                <p className="text-[11px] uppercase tracking-wide text-zinc-500">
                  Versiones en conflicto
                </p>
                {conflict.revisionIds.map((revisionId) => {
                  const revision = revisionsById.get(revisionId);
                  if (!revision) return null;

                  return (
                    <div
                      key={revisionId}
                      className="rounded-lg border border-zinc-800 bg-zinc-950/60 p-2"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="text-[11px] text-zinc-500">
                          {formatDateTime(revision.createdAt)}
                        </span>
                        <button
                          type="button"
                          onClick={() =>
                            void onResolveConflict(session.id, revisionId)
                          }
                          disabled={busy}
                          className="rounded-lg border border-amber-800/70 px-2.5 py-1 text-[11px] text-amber-200 transition hover:border-amber-600 hover:text-amber-100 disabled:opacity-50"
                        >
                          Elegir esta versión
                        </button>
                      </div>
                      <p className="mt-1 whitespace-pre-wrap text-sm text-zinc-300">
                        {revision.text}
                      </p>
                    </div>
                  );
                })}
              </div>
            ))}
          </div>
        </div>
      )}

      {history.length > 0 && (
        <details
          open
          className="mt-3 rounded-xl border border-zinc-800 bg-zinc-950/40 px-3 py-2"
        >
          <summary className="cursor-pointer select-none text-xs text-zinc-400 transition hover:text-zinc-200">
            Historial de evoluciones ({history.length})
          </summary>
          <ol className="mt-3 flex flex-col gap-3">
            {history.map((revision, index) => (
              <li
                key={revision.id}
                className="border-l border-zinc-800 pl-3"
              >
                <div className="text-[11px] text-zinc-500">
                  {formatDateTime(revision.createdAt)} · versión {index + 1}
                </div>
                <p className="mt-1 whitespace-pre-wrap text-sm text-zinc-300">
                  {revision.text}
                </p>
              </li>
            ))}
          </ol>
        </details>
      )}

      <div className="mt-4 flex flex-col gap-3">
        {session.attachments.length > 0 ? (
          <div className="flex flex-wrap gap-3">
            {session.attachments.map((attachment) => (
              <figure key={attachment.hash} className="flex flex-col gap-1">
                <Thumbnail
                  hash={attachment.hash}
                  hasThumbnail={attachment.hasThumbnail}
                  hasClinical={attachment.hasClinical}
                  alt={attachment.label ?? "Foto clínica"}
                  onOpen={(hash) =>
                    setViewer({
                      hash,
                      alt: attachment.label ?? "Foto clínica",
                    })
                  }
                />
                <figcaption className="flex max-w-24 flex-col gap-0.5 text-[10px] text-zinc-500">
                  {attachment.label && (
                    <span className="truncate">{attachment.label}</span>
                  )}
                  <button
                    type="button"
                    onClick={() =>
                      onEditBodyZone(
                        session.id,
                        attachment.hash,
                        attachment.bodyZone,
                      )
                    }
                    className="inline-flex items-center gap-1 truncate text-left text-emerald-400/80 transition hover:text-emerald-300"
                  >
                    <MapPin className="h-3 w-3 shrink-0" />
                    {attachment.bodyZone ?? "Zona corporal"}
                  </button>
                </figcaption>
              </figure>
            ))}
          </div>
        ) : (
          <p className="text-xs text-zinc-600">Sin fotos.</p>
        )}

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => void onAddPhotos(session.id)}
            disabled={busy}
            className="inline-flex items-center gap-2 self-start rounded-lg border border-zinc-800 px-3 py-1.5 text-xs text-zinc-300 transition hover:border-zinc-700 hover:text-zinc-100 disabled:opacity-50"
          >
            <ImagePlus className="h-3.5 w-3.5" />
            {busy ? "Agregando…" : "Agregar fotos"}
          </button>

          {onCapturePhotos && (
            <button
              type="button"
              onClick={() => onCapturePhotos(session.id)}
              disabled={busy}
              className="inline-flex items-center gap-2 self-start rounded-lg border border-zinc-800 px-3 py-1.5 text-xs text-zinc-300 transition hover:border-zinc-700 hover:text-zinc-100 disabled:opacity-50"
            >
              <Camera className="h-3.5 w-3.5" />
              Capturar fotos
            </button>
          )}
        </div>
      </div>

      <form className="mt-5 flex flex-col gap-2" onSubmit={submit}>
        <label
          htmlFor={`note-${session.id}`}
          className="text-[11px] uppercase tracking-wide text-zinc-500"
        >
          Nueva evolución
        </label>
        <textarea
          id={`note-${session.id}`}
          value={draft}
          onChange={(event) => setDraft(event.currentTarget.value)}
          disabled={disabled}
          rows={3}
          placeholder="Dictá o escribí la evolución clínica…"
          className="min-h-28 w-full resize-y rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-base text-zinc-100 outline-none transition focus:border-emerald-500/60 disabled:opacity-60"
        />
        <div className="flex flex-wrap items-center gap-3">
          <button
            type="submit"
            disabled={disabled || !draft.trim()}
            className="inline-flex items-center justify-center rounded-lg bg-emerald-500 px-4 py-2 text-sm font-medium text-zinc-950 transition hover:bg-emerald-400 disabled:opacity-50"
          >
            {saving || busy ? "Guardando…" : "Guardar evolución"}
          </button>
          <span className="text-[11px] text-zinc-600">
            Se guarda como revisión nueva; las anteriores no se borran.
          </span>
        </div>
      </form>

      {viewer && (
        <PhotoLightbox
          hash={viewer.hash}
          alt={viewer.alt}
          onClose={() => setViewer(null)}
        />
      )}
    </article>
  );
}
