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
      <div className="rounded-2xl border border-line bg-surface p-6">
        <div className="flex items-start justify-between gap-4">
          <div className="flex items-start gap-3">
            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-accent/10 text-accent-soft">
              <Stethoscope className="h-5 w-5" />
            </div>
            <div>
              <h2 className="text-lg font-semibold">Perfil profesional</h2>
              <p className="mt-1 text-sm text-fg-muted">
                Estos datos encabezan los informes PDF y Markdown.
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={onBack}
            disabled={busy || saving}
            className="inline-flex items-center gap-1.5 rounded-lg border border-line px-3 py-2 text-sm text-fg transition hover:border-line-strong hover:text-fg disabled:opacity-50"
          >
            <ArrowLeft className="h-4 w-4" />
            Volver
          </button>
        </div>

        <p className="mt-4 text-xs leading-relaxed text-fg-subtle">
          La app es de un solo usuario: hay un único perfil por bóveda. El
          nombre y la matrícula son obligatorios para generar informes; la
          especialidad es opcional.
        </p>

        {formError && (
          <p
            role="alert"
            className="mt-4 rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-sm text-danger"
          >
            {formError}
          </p>
        )}

        <form className="mt-5 flex flex-col gap-4" onSubmit={submit}>
          <label className="flex flex-col gap-1.5 text-sm text-fg">
            Nombre y apellido
            <input
              value={fullName}
              onChange={(event) => setFullName(event.currentTarget.value)}
              autoComplete="name"
              className="rounded-lg border border-line bg-elevated px-3 py-2 text-base text-fg outline-none transition focus:border-accent/60"
              placeholder="Dra. María Paz"
            />
          </label>

          <div className="grid gap-4 sm:grid-cols-2">
            <label className="flex flex-col gap-1.5 text-sm text-fg">
              Especialidad
              <input
                value={specialty}
                onChange={(event) => setSpecialty(event.currentTarget.value)}
                autoComplete="off"
                className="rounded-lg border border-line bg-elevated px-3 py-2 text-base text-fg outline-none transition focus:border-accent/60"
                placeholder="Dermatología"
              />
            </label>

            <label className="flex flex-col gap-1.5 text-sm text-fg">
              Matrícula / registro
              <input
                value={licenseNumber}
                onChange={(event) =>
                  setLicenseNumber(event.currentTarget.value)
                }
                autoComplete="off"
                className="rounded-lg border border-line bg-elevated px-3 py-2 font-mono text-base text-fg outline-none transition focus:border-accent/60"
                placeholder="MP 12345"
              />
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-3">
            <button
              type="submit"
              disabled={busy || saving}
              className="inline-flex items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-medium text-on-accent transition hover:bg-accent-hover disabled:opacity-50"
            >
              <Check className="h-4 w-4" />
              {saving || busy ? "Guardando…" : "Guardar perfil"}
            </button>
            <span className="text-[11px] text-fg-subtle">
              Se guarda cifrado dentro de la bóveda.
            </span>
          </div>
        </form>
      </div>
    </section>
  );
}
