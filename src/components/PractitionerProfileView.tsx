import { useState, type FormEvent } from "react";
import { ArrowLeft, Check, Stethoscope } from "lucide-react";

import type { PractitionerProfile } from "../types";

type PractitionerProfileViewProps = {
  profile: PractitionerProfile;
  busy: boolean;
  onBack: () => void;
  onSave: (profile: PractitionerProfile) => Promise<boolean>;
};

export function PractitionerProfileView({
  profile,
  busy,
  onBack,
  onSave,
}: PractitionerProfileViewProps) {
  const [fullName, setFullName] = useState(profile.fullName);
  const [specialty, setSpecialty] = useState(profile.specialty);
  const [licenseNumber, setLicenseNumber] = useState(profile.licenseNumber);
  const [saving, setSaving] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (saving || busy) return;

    if (!fullName.trim()) {
      setFormError("Ingresá el nombre y apellido del profesional.");
      return;
    }
    if (!licenseNumber.trim()) {
      setFormError("Ingresá la matrícula o registro profesional.");
      return;
    }

    setFormError(null);
    setSaving(true);
    const saved = await onSave({
      fullName,
      specialty,
      licenseNumber,
    });
    setSaving(false);

    if (saved) {
      setFullName((value) => value.trim());
      setSpecialty((value) => value.trim());
      setLicenseNumber((value) => value.trim());
    }
  }

  return (
    <section className="flex flex-col gap-4">
      <div className="rounded-2xl border border-zinc-800 bg-zinc-900/60 p-6">
        <div className="flex items-start justify-between gap-4">
          <div className="flex items-start gap-3">
            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-emerald-500/10 text-emerald-400">
              <Stethoscope className="h-5 w-5" />
            </div>
            <div>
              <h2 className="text-lg font-semibold">Perfil profesional</h2>
              <p className="mt-1 text-sm text-zinc-400">
                Estos datos encabezan los informes PDF y Markdown.
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={onBack}
            disabled={busy || saving}
            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-800 px-3 py-2 text-sm text-zinc-300 transition hover:border-zinc-700 hover:text-zinc-100 disabled:opacity-50"
          >
            <ArrowLeft className="h-4 w-4" />
            Volver
          </button>
        </div>

        <p className="mt-4 text-xs leading-relaxed text-zinc-500">
          La app es de un solo usuario: hay un único perfil por bóveda. El
          nombre y la matrícula son obligatorios para generar informes; la
          especialidad es opcional.
        </p>

        {formError && (
          <p
            role="alert"
            className="mt-4 rounded-lg border border-red-900/60 bg-red-950/40 px-3 py-2 text-sm text-red-200"
          >
            {formError}
          </p>
        )}

        <form className="mt-5 flex flex-col gap-4" onSubmit={submit}>
          <label className="flex flex-col gap-1.5 text-sm text-zinc-300">
            Nombre y apellido
            <input
              value={fullName}
              onChange={(event) => setFullName(event.currentTarget.value)}
              autoComplete="name"
              className="rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-base text-zinc-100 outline-none transition focus:border-emerald-500/60"
              placeholder="Dra. María Paz"
            />
          </label>

          <div className="grid gap-4 sm:grid-cols-2">
            <label className="flex flex-col gap-1.5 text-sm text-zinc-300">
              Especialidad
              <input
                value={specialty}
                onChange={(event) => setSpecialty(event.currentTarget.value)}
                autoComplete="off"
                className="rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-base text-zinc-100 outline-none transition focus:border-emerald-500/60"
                placeholder="Dermatología"
              />
            </label>

            <label className="flex flex-col gap-1.5 text-sm text-zinc-300">
              Matrícula / registro
              <input
                value={licenseNumber}
                onChange={(event) =>
                  setLicenseNumber(event.currentTarget.value)
                }
                autoComplete="off"
                className="rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 font-mono text-base text-zinc-100 outline-none transition focus:border-emerald-500/60"
                placeholder="MP 12345"
              />
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-3">
            <button
              type="submit"
              disabled={busy || saving}
              className="inline-flex items-center justify-center gap-2 rounded-lg bg-emerald-500 px-4 py-2 text-sm font-medium text-zinc-950 transition hover:bg-emerald-400 disabled:opacity-50"
            >
              <Check className="h-4 w-4" />
              {saving || busy ? "Guardando…" : "Guardar perfil"}
            </button>
            <span className="text-[11px] text-zinc-600">
              Se guarda cifrado dentro de la bóveda.
            </span>
          </div>
        </form>
      </div>
    </section>
  );
}
