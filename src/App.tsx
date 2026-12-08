import { useEffect, useRef, useState, type ClipboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  AlertTriangle,
  ArchiveRestore,
  Camera,
  Check,
  Download,
  FileArchive,
  Lock,
  MapPin,
  Moon,
  Sun,
  Unlock,
  Upload,
  UserRound,
  Users,
  X,
} from "lucide-react";

import { CaptureView } from "./components/CaptureView";
import { BodyMapPicker } from "./components/BodyMapPicker";
import { ExportDialog } from "./components/ExportDialog";
import { PatientDetailView } from "./components/PatientDetailView";
import { PractitionerProfileView } from "./components/PractitionerProfileView";
import { formatBytes, formatDate } from "./lib/format";
import { useTheme } from "./lib/theme";
import type {
  CreatedVault,
  ExportSummary,
  MediaInfo,
  MergeSummary,
  NewRevision,
  PatientDetail,
  PatientSummary,
  PractitionerProfile,
  RestoredVault,
  SavedPhoto,
  VaultStatus,
  VaultSummary,
} from "./types";

const IMAGE_EXTENSIONS = [
  "jpg",
  "jpeg",
  "png",
  "webp",
  "tif",
  "tiff",
  "bmp",
  "gif",
];

function emptyWords(): string[] {
  return Array<string>(12).fill("");
}

type PendingPhoto = {
  info: MediaInfo;
  url: string;
  bodyZone: string | null;
};

type ZoneTarget =
  | { kind: "pending"; hash: string; current: string | null }
  | {
      kind: "session";
      sessionId: string;
      hash: string;
      current: string | null;
    };

function App() {
  const { theme, toggle: toggleTheme } = useTheme();
  const [status, setStatus] = useState<VaultStatus | null>(null);
  const [password, setPassword] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [phrase, setPhrase] = useState<string | null>(null);
  const [pendingPhotos, setPendingPhotos] = useState<PendingPhoto[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [recovering, setRecovering] = useState(false);
  const [restoring, setRestoring] = useState(false);
  const [restorePath, setRestorePath] = useState<string | null>(null);
  const [words, setWords] = useState<string[]>(emptyWords);
  const [newPassword, setNewPassword] = useState("");
  const [newConfirmation, setNewConfirmation] = useState("");
  const [wordlist, setWordlist] = useState<string[]>([]);
  const [patientName, setPatientName] = useState("");
  const [patientCode, setPatientCode] = useState("");
  const [saveMode, setSaveMode] = useState<"new" | "existing">("new");
  const [selectedPatientId, setSelectedPatientId] = useState("");
  const [patients, setPatients] = useState<PatientSummary[]>([]);
  const [patientQuery, setPatientQuery] = useState("");
  const [selectedPatient, setSelectedPatient] = useState<PatientDetail | null>(null);
  const [profile, setProfile] = useState<PractitionerProfile | null>(null);
  const [profileOpen, setProfileOpen] = useState(false);
  const [captureOpen, setCaptureOpen] = useState(false);
  const [captureSessionId, setCaptureSessionId] = useState<string | null>(null);
  const [exportOpen, setExportOpen] = useState(false);
  const [zoneTarget, setZoneTarget] = useState<ZoneTarget | null>(null);
  const [showArchived, setShowArchived] = useState(false);
  const [directoryVersion, setDirectoryVersion] = useState(0);
  const pendingUrlsRef = useRef<string[]>([]);

  const exists = status?.exists ?? false;
  const unlocked = status?.unlocked ?? false;
  const summary = status?.summary ?? null;
  const canCreate = status?.canCreate ?? false;
  const devCreate = status?.devCreate ?? false;

  useEffect(() => {
    let cancelled = false;
    invoke<VaultStatus>("vault_status")
      .then((value) => {
        if (!cancelled) setStatus(value);
      })
      .catch((cause) => {
        if (!cancelled) setError(String(cause));
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    invoke<string[]>("bip39_wordlist")
      .then((value) => {
        if (!cancelled) setWordlist(value);
      })
      .catch(() => {
        // El autocompletado es opcional; los campos siguen funcionando.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!unlocked) {
      setPatients([]);
      setSelectedPatient(null);
      return;
    }

    let active = true;
    invoke<PatientSummary[]>("list_patients", { query: patientQuery })
      .then((list) => {
        if (active) setPatients(list);
      })
      .catch((cause) => {
        if (active) setError(String(cause));
      });

    return () => {
      active = false;
    };
  }, [unlocked, patientQuery, directoryVersion]);

  useEffect(() => {
    return () => {
      pendingUrlsRef.current.forEach((url) => URL.revokeObjectURL(url));
      pendingUrlsRef.current = [];
    };
  }, []);

  function clearPending() {
    pendingUrlsRef.current.forEach((url) => URL.revokeObjectURL(url));
    pendingUrlsRef.current = [];
    setPendingPhotos([]);
  }

  function replacePending(photos: PendingPhoto[]) {
    clearPending();
    pendingUrlsRef.current = photos.map((photo) => photo.url);
    setPendingPhotos(photos);
  }

  async function run<T>(task: () => Promise<T>): Promise<T | null> {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      return await task();
    } catch (cause) {
      setError(String(cause));
      return null;
    } finally {
      setBusy(false);
    }
  }

  async function createVault() {
    if (password.length < 8) {
      setError("Usá una contraseña de al menos 8 caracteres.");
      return;
    }
    if (password !== confirmation) {
      setError("Las contraseñas no coinciden.");
      return;
    }

    const created = await run(() =>
      invoke<CreatedVault>("create_vault", { password }),
    );
    if (!created) return;

    setPhrase(created.phrase);
    setStatus((current) => ({
      exists: true,
      unlocked: true,
      summary: created.summary,
      canCreate: current?.canCreate ?? false,
      devCreate: current?.devCreate ?? false,
      android: current?.android ?? false,
    }));
    setPassword("");
    setConfirmation("");
  }

  async function unlockVault() {
    if (!password) {
      setError("Ingresá la contraseña.");
      return;
    }

    const summary = await run(() =>
      invoke<VaultSummary>("unlock_vault", { password }),
    );
    if (!summary) return;

    setStatus((current) => ({
      exists: true,
      unlocked: true,
      summary,
      canCreate: current?.canCreate ?? false,
      devCreate: current?.devCreate ?? false,
      android: current?.android ?? false,
    }));
    setPassword("");
    if (summary.recoveredFromBackup) {
      setNotice(
        "La bóveda principal estaba dañada; se restauró desde el respaldo.",
      );
    }
  }

  async function lockVault() {
    const locked = await run(async () => {
      await invoke("lock_vault");
      return true;
    });
    if (!locked) return;

    setStatus((current) => ({
      exists: true,
      unlocked: false,
      summary: null,
      canCreate: current?.canCreate ?? false,
      devCreate: current?.devCreate ?? false,
      android: current?.android ?? false,
    }));
    clearPending();
    setPhrase(null);
    setPassword("");
    setRecovering(false);
    setRestoring(false);
    setRestorePath(null);
    setWords(emptyWords());
    setNewPassword("");
    setNewConfirmation("");
    setPatientName("");
    setPatientCode("");
    setSaveMode("new");
    setSelectedPatientId("");
    setPatients([]);
    setPatientQuery("");
    setSelectedPatient(null);
    setProfile(null);
    setProfileOpen(false);
    setCaptureOpen(false);
    setCaptureSessionId(null);
    setExportOpen(false);
    setZoneTarget(null);
    setShowArchived(false);
  }

  function startRecovery() {
    setRecovering(true);
    setError(null);
    setNotice(null);
    setPassword("");
  }

  function cancelRecovery() {
    setRecovering(false);
    setWords(emptyWords());
    setNewPassword("");
    setNewConfirmation("");
    setError(null);
  }

  async function startRestore() {
    const path = await run(() =>
      open({
        multiple: false,
        directory: false,
        filters: [{ name: "Paquete Fichio VE", extensions: ["zip"] }],
      }),
    );
    if (!path || Array.isArray(path)) return;

    setRestorePath(path);
    setRestoring(true);
    setPassword("");
    setError(null);
    setNotice(null);
  }

  function cancelRestore() {
    setRestoring(false);
    setRestorePath(null);
    setPassword("");
    setError(null);
  }

  async function restoreVault() {
    if (!restorePath) {
      setError("Elegí un paquete .zip.");
      return;
    }
    if (!password) {
      setError("Ingresá la contraseña que usás en Android.");
      return;
    }

    const restored = await run(() =>
      invoke<RestoredVault>("restore_vault_zip", {
        path: restorePath,
        password,
      }),
    );
    if (!restored) {
      setPassword("");
      return;
    }

    setStatus((current) => ({
      exists: true,
      unlocked: true,
      summary: restored.summary,
      canCreate: current?.canCreate ?? false,
      devCreate: current?.devCreate ?? false,
      android: current?.android ?? false,
    }));
    setRestoring(false);
    setRestorePath(null);
    setPassword("");
    setDirectoryVersion((version) => version + 1);
    setNotice(
      restored.missingMedia > 0
        ? `Bóveda restaurada, pero faltan ${restored.missingMedia} ${
            restored.missingMedia === 1 ? "foto" : "fotos"
          } en el paquete. Pedí una exportación completa desde el otro dispositivo.`
        : `Bóveda restaurada: ${restored.summary.patients} ${
            restored.summary.patients === 1 ? "paciente" : "pacientes"
          }, ${restored.summary.sessions} ${
            restored.summary.sessions === 1 ? "sesión" : "sesiones"
          } y ${restored.mediaFiles} ${
            restored.mediaFiles === 1 ? "archivo de medios" : "archivos de medios"
          }.`,
    );
  }

  async function exportVault(kind: "full" | "inc") {
    setExportOpen(false);
    const isAndroid = status?.android ?? false;
    let finalPath: string | null = null;

    if (!isAndroid) {
      const today = new Date().toISOString().slice(0, 10);
      const path = await run(() =>
        save({
          defaultPath: `fichio-ve-${kind}-${today}.zip`,
          filters: [{ name: "Paquete Fichio VE", extensions: ["zip"] }],
        }),
      );
      if (!path) return;
      finalPath = path.toLowerCase().endsWith(".zip") ? path : `${path}.zip`;
    }

    const exported = await run(() =>
      invoke<ExportSummary>("export_vault_zip", {
        path: finalPath,
        kind,
      }),
    );
    if (!exported) return;

    const label =
      exported.kind === "inc" ? "Paquete incremental" : "Bóveda exportada";
    const parts = [
      `${label}: ${exported.mediaCount} ${
        exported.mediaCount === 1 ? "foto" : "fotos"
      } (${formatBytes(exported.mediaBytes)}).`,
    ];
    if (exported.kind === "inc" && exported.mediaCount === 0) {
      parts.push("No había fotos nuevas para incluir.");
    }
    if (exported.missingMedia > 0) {
      parts.push(
        `Faltan ${exported.missingMedia} ${
          exported.missingMedia === 1 ? "foto local" : "fotos locales"
        }; el paquete no las incluye.`,
      );
    }
    if (!exported.exportedMarked) {
      parts.push(
        "No se pudo registrar qué fotos salieron; el próximo paquete incremental las incluirá de nuevo.",
      );
    }
    setNotice(parts.join(" "));
  }

  async function importVault() {
    const path = await run(() =>
      open({
        multiple: false,
        directory: false,
        filters: [{ name: "Paquete Fichio VE", extensions: ["zip"] }],
      }),
    );
    if (!path || Array.isArray(path)) return;

    const merged = await run(() =>
      invoke<MergeSummary>("merge_vault_zip", { path }),
    );
    if (!merged) return;

    setDirectoryVersion((version) => version + 1);

    if (selectedPatient) {
      try {
        const detail = await invoke<PatientDetail>("get_patient", {
          patientId: selectedPatient.patient.id,
          includeArchived: showArchived,
        });
        setSelectedPatient(detail);
      } catch (cause) {
        setError(String(cause));
      }
    }

    try {
      const next = await invoke<VaultStatus>("vault_status");
      setStatus(next);
    } catch {
      // El merge ya se aplicó; el resumen se actualiza en el próximo listado.
    }

    const parts = [
      `Paquete importado: ${merged.patientsAdded} ${
        merged.patientsAdded === 1 ? "paciente nuevo" : "pacientes nuevos"
      }, ${merged.sessionsAdded} ${
        merged.sessionsAdded === 1 ? "sesión nueva" : "sesiones nuevas"
      } y ${merged.revisionsAdded} ${
        merged.revisionsAdded === 1 ? "revisión" : "revisiones"
      }.`,
    ];
    if (merged.attachmentsAdded > 0) {
      parts.push(
        `${merged.attachmentsAdded} ${
          merged.attachmentsAdded === 1 ? "foto agregada" : "fotos agregadas"
        }.`,
      );
    }
    if (merged.conflicts > 0) {
      parts.push(
        `${merged.conflicts} ${
          merged.conflicts === 1 ? "sesión con conflicto" : "sesiones con conflicto"
        } de evolución.`,
      );
    }
    if (merged.missingMedia > 0) {
      parts.push(
        `Faltan ${merged.missingMedia} ${
          merged.missingMedia === 1 ? "foto" : "fotos"
        }; pedí un paquete completo desde el otro dispositivo.`,
      );
    }
    setNotice(parts.join(" "));
  }

  function updateWord(index: number, value: string) {
    setWords((current) =>
      current.map((word, position) =>
        position === index ? value.trim().toLowerCase() : word,
      ),
    );
  }

  function pastePhrase(event: ClipboardEvent<HTMLInputElement>) {
    const parts = event.clipboardData
      .getData("text")
      .trim()
      .toLowerCase()
      .split(/\s+/)
      .filter(Boolean)
      .slice(0, 12);

    if (parts.length <= 1) return;

    event.preventDefault();
    const next = emptyWords();
    parts.forEach((word, index) => {
      next[index] = word;
    });
    setWords(next);
  }

  async function recoverVault() {
    if (words.some((word) => !word.trim())) {
      setError("Completá las 12 palabras.");
      return;
    }
    if (newPassword.length < 8) {
      setError("Usá una contraseña de al menos 8 caracteres.");
      return;
    }
    if (newPassword !== newConfirmation) {
      setError("Las contraseñas no coinciden.");
      return;
    }

    const phrase = words.map((word) => word.trim()).join(" ");
    const summary = await run(() =>
      invoke<VaultSummary>("recover_vault", { phrase, newPassword }),
    );
    if (!summary) return;

    setStatus((current) => ({
      exists: true,
      unlocked: true,
      summary,
      canCreate: current?.canCreate ?? false,
      devCreate: current?.devCreate ?? false,
      android: current?.android ?? false,
    }));
    setRecovering(false);
    setWords(emptyWords());
    setNewPassword("");
    setNewConfirmation("");
    setNotice(
      summary.recoveredFromBackup
        ? "Contraseña actualizada y bóveda restaurada desde el respaldo. La contraseña anterior ya no funciona."
        : "Contraseña actualizada. La contraseña anterior ya no funciona.",
    );
  }

  async function addFromFile() {
    const paths = await run(() =>
      open({
        multiple: true,
        directory: false,
        filters: [{ name: "Imágenes", extensions: IMAGE_EXTENSIONS }],
      }),
    );
    if (!paths) return;

    const list = Array.isArray(paths) ? paths : [paths];
    if (list.length === 0) return;

    setPatientName("");
    setPatientCode("");
    setSaveMode("new");
    setSelectedPatientId("");

    const loaded = await run(async () => {
      const entries: PendingPhoto[] = [];
      const seen = new Set<string>();

      try {
        for (const path of list) {
          const info = await invoke<MediaInfo>("ingest_file", { path });
          if (seen.has(info.hash)) continue;
          seen.add(info.hash);

          const bytes = await invoke<ArrayBuffer>("read_thumbnail", {
            hash: info.hash,
          });
          entries.push({
            info,
            url: URL.createObjectURL(
              new Blob([bytes], { type: "image/webp" }),
            ),
            bodyZone: null,
          });
        }
      } catch (cause) {
        entries.forEach((entry) => URL.revokeObjectURL(entry.url));
        throw cause;
      }

      return entries;
    });
    if (!loaded) return;

    if (loaded.length === 0) {
      setError("No se agregó ninguna foto distinta.");
      return;
    }

    replacePending(loaded);
  }

  async function handleCaptured(info: MediaInfo) {
    if (pendingPhotos.some((photo) => photo.info.hash === info.hash)) {
      setNotice("Esa foto ya está en la lista para guardar.");
      return;
    }

    try {
      const bytes = await invoke<ArrayBuffer>("read_thumbnail", {
        hash: info.hash,
      });
      const url = URL.createObjectURL(
        new Blob([bytes], { type: "image/webp" }),
      );
      pendingUrlsRef.current.push(url);
      setPendingPhotos((current) => [
        ...current,
        { info, url, bodyZone: null },
      ]);
      setNotice("Foto capturada. Asignala a un paciente para guardarla.");
    } catch (cause) {
      setError(String(cause));
      throw cause;
    }
  }

  function startCapture() {
    setCaptureSessionId(null);
    setCaptureOpen(true);
  }

  function startSessionCapture(sessionId: string) {
    setCaptureSessionId(sessionId);
    setCaptureOpen(true);
  }

  async function addCapturedToSession(
    sessionId: string,
    infos: MediaInfo[],
  ): Promise<void> {
    const hashes = infos.map((info) => info.hash);
    if (hashes.length === 0) return;

    try {
      const detail = await invoke<PatientDetail>("add_photos_to_session", {
        sessionId,
        hashes,
        includeArchived: showArchived,
      });
      setSelectedPatient(detail);
      setDirectoryVersion((version) => version + 1);
      setNotice(
        `${hashes.length} ${
          hashes.length === 1 ? "foto agregada" : "fotos agregadas"
        } a la sesión.`,
      );
    } catch (cause) {
      setError(String(cause));
      throw cause;
    }
  }

  async function savePhoto() {
    if (pendingPhotos.length === 0) return;
    if (saveMode === "existing") {
      if (!selectedPatientId) {
        setError("Elegí un paciente.");
        return;
      }
    } else if (!patientName.trim()) {
      setError("Ingresá el nombre del paciente.");
      return;
    }

    const hashes = pendingPhotos.map((photo) => photo.info.hash);
    const zones = pendingPhotos
      .filter(
        (photo): photo is PendingPhoto & { bodyZone: string } =>
          photo.bodyZone !== null,
      )
      .map((photo) => ({
        hash: photo.info.hash,
        bodyZone: photo.bodyZone,
      }));

    const saved = await run(() =>
      invoke<SavedPhoto>("save_photos_to_session", {
        hashes,
        patientId: saveMode === "existing" ? selectedPatientId : null,
        patientName: saveMode === "new" ? patientName : "",
        patientCode: saveMode === "new" ? patientCode : "",
      }),
    );
    if (!saved) return;

    let detail: PatientDetail | null = null;
    let zoneError: string | null = null;
    if (zones.length > 0) {
      try {
        detail = await invoke<PatientDetail>("set_photo_body_zones", {
          sessionId: saved.sessionId,
          zones,
          includeArchived: false,
        });
      } catch (cause) {
        zoneError = String(cause);
      }
    }

    setStatus((current) =>
      current && current.summary
        ? {
            ...current,
            summary: {
              ...current.summary,
              patients: saved.patients,
              sessions: saved.sessions,
            },
          }
        : current,
    );
    setDirectoryVersion((version) => version + 1);
    clearPending();
    setPatientName("");
    setPatientCode("");
    setSaveMode("new");
    setSelectedPatientId("");
    setNotice(
      `${hashes.length} foto${
        hashes.length === 1 ? "" : "s"
      } guardada${hashes.length === 1 ? "" : "s"} en una sesión nueva de ${
        saved.patientName
      } (${saved.patientCode}).${
        zoneError ? ` No se pudo asignar la zona corporal: ${zoneError}` : ""
      }`,
    );
    if (detail) {
      setSelectedPatient(detail);
    } else {
      void openPatient(saved.patientId);
    }
  }

  async function openPatient(
    patientId: string,
    includeArchived = showArchived,
  ) {
    setBusy(true);
    setError(null);
    try {
      const detail = await invoke<PatientDetail>("get_patient", {
        patientId,
        includeArchived,
      });
      setSelectedPatient(detail);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setBusy(false);
    }
  }

  async function openProfile() {
    const value = await run(() =>
      invoke<PractitionerProfile>("get_practitioner_profile"),
    );
    if (!value) return;

    setProfile(value);
    setProfileOpen(true);
  }

  async function saveProfile(next: PractitionerProfile): Promise<boolean> {
    const saved = await run(() =>
      invoke<PractitionerProfile>("update_practitioner_profile", {
        fullName: next.fullName,
        specialty: next.specialty,
        licenseNumber: next.licenseNumber,
      }),
    );
    if (!saved) return false;

    setProfile(saved);
    setNotice("Perfil profesional guardado.");
    return true;
  }

  async function toggleArchive(sessionId: string, archived: boolean) {
    const detail = await run(() =>
      invoke<PatientDetail>("set_session_archived", {
        sessionId,
        archived,
        includeArchived: showArchived,
      }),
    );
    if (!detail) return;

    setSelectedPatient(detail);
    setDirectoryVersion((version) => version + 1);
    setNotice(
      archived
        ? "Sesión archivada. Se conserva en el historial clínico."
        : "Sesión desarchivada.",
    );
  }

  async function addPhotosToSession(sessionId: string) {
    const result = await run(async () => {
      const paths = await open({
        multiple: true,
        directory: false,
        filters: [{ name: "Imágenes", extensions: IMAGE_EXTENSIONS }],
      });
      if (!paths) return null;

      const list = Array.isArray(paths) ? paths : [paths];
      if (list.length === 0) return null;

      const hashes: string[] = [];
      for (const path of list) {
        const info = await invoke<MediaInfo>("ingest_file", { path });
        hashes.push(info.hash);
      }

      const detail = await invoke<PatientDetail>("add_photos_to_session", {
        sessionId,
        hashes,
        includeArchived: showArchived,
      });

      return { detail, count: hashes.length };
    });
    if (!result) return;

    setSelectedPatient(result.detail);
    setDirectoryVersion((version) => version + 1);
    setNotice(
      `${result.count} foto${result.count === 1 ? "" : "s"} agregada${
        result.count === 1 ? "" : "s"
      } a la sesión.`,
    );
  }

  async function addNote(sessionId: string, text: string): Promise<boolean> {
    const saved = await run(() =>
      invoke<NewRevision>("add_note_revision", { sessionId, text }),
    );
    if (!saved) return false;

    setDirectoryVersion((version) => version + 1);
    setNotice("Evolución guardada.");

    if (selectedPatient) {
      try {
        const detail = await invoke<PatientDetail>("get_patient", {
          patientId: saved.patientId,
          includeArchived: showArchived,
        });
        setSelectedPatient(detail);
      } catch (cause) {
        setError(String(cause));
      }
    }

    return true;
  }

  async function resolveConflict(
    sessionId: string,
    revisionId: string,
  ): Promise<boolean> {
    const saved = await run(() =>
      invoke<NewRevision>("resolve_note_conflict", {
        sessionId,
        chosenRevisionId: revisionId,
      }),
    );
    if (!saved) return false;

    setDirectoryVersion((version) => version + 1);
    setNotice(
      "Conflicto resuelto. Se agregó una revisión nueva; las anteriores se conservan.",
    );

    if (selectedPatient) {
      try {
        const detail = await invoke<PatientDetail>("get_patient", {
          patientId: saved.patientId,
          includeArchived: showArchived,
        });
        setSelectedPatient(detail);
      } catch (cause) {
        setError(String(cause));
      }
    }

    return true;
  }

  function openSessionZone(
    sessionId: string,
    hash: string,
    current: string | null,
  ) {
    setZoneTarget({ kind: "session", sessionId, hash, current });
  }

  async function applyZone(zone: string | null) {
    if (!zoneTarget) return;

    if (zoneTarget.kind === "pending") {
      setPendingPhotos((current) =>
        current.map((photo) =>
          photo.info.hash === zoneTarget.hash
            ? { ...photo, bodyZone: zone }
            : photo,
        ),
      );
      setZoneTarget(null);
      return;
    }

    try {
      const detail = await invoke<PatientDetail>("set_photo_body_zones", {
        sessionId: zoneTarget.sessionId,
        zones: [{ hash: zoneTarget.hash, bodyZone: zone }],
        includeArchived: showArchived,
      });
      setSelectedPatient(detail);
      setDirectoryVersion((version) => version + 1);
      setNotice(
        zone
          ? "Zona corporal actualizada."
          : "Zona corporal quitada de la foto.",
      );
      setZoneTarget(null);
    } catch (cause) {
      setError(String(cause));
      throw cause;
    }
  }

  function confirmPhrase() {
    setPhrase(null);
    setNotice(
      "La frase recupera la clave, no las fotos: para un respaldo completo necesitás una copia de la bóveda.",
    );
  }

  return (
    <main className="min-h-dvh bg-canvas text-fg">
      <div className="mx-auto flex min-h-dvh w-full max-w-3xl flex-col gap-6 px-4 pt-safe pb-safe sm:px-6 sm:pt-10 sm:pb-10">
        <header className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
          <div className="flex items-center gap-3">
            <img
              src="/logo2.svg"
              alt=""
              aria-hidden="true"
              className="h-11 w-11"
            />
            <div>
              <h1 className="text-xl font-semibold tracking-tight">Fichio VE</h1>
              <p className="text-sm text-fg-muted">Bóveda local cifrada</p>
            </div>
            <button
              type="button"
              onClick={toggleTheme}
              aria-label={theme === "dark" ? "Cambiar a tema claro" : "Cambiar a tema oscuro"}
              title={theme === "dark" ? "Tema claro" : "Tema oscuro"}
              className="ml-auto rounded-lg border border-line p-2 text-fg-muted transition hover:border-line-strong hover:text-fg sm:ml-1"
            >
              {theme === "dark" ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
            </button>
          </div>

          {unlocked && (
            <div className="grid grid-cols-2 gap-2 sm:flex sm:flex-wrap sm:items-center">
              {status?.android && (
                <button
                  type="button"
                  onClick={() => startCapture()}
                  disabled={busy}
                  className="flex items-center justify-center gap-2 rounded-lg bg-accent px-3 py-2 text-sm font-medium text-on-accent transition hover:bg-accent-hover disabled:opacity-50"
                >
                  <Camera className="h-4 w-4" />
                  Capturar
                </button>
              )}
              <button
                type="button"
                onClick={() => setExportOpen(true)}
                disabled={busy}
                className="flex items-center justify-center gap-2 rounded-lg border border-line px-3 py-2 text-sm text-fg transition hover:border-line-strong hover:text-fg disabled:opacity-50"
              >
                <Download className="h-4 w-4" />
                Exportar
              </button>
              <button
                type="button"
                onClick={() => void openProfile()}
                disabled={busy}
                className="flex items-center justify-center gap-2 rounded-lg border border-line px-3 py-2 text-sm text-fg transition hover:border-line-strong hover:text-fg disabled:opacity-50"
              >
                <UserRound className="h-4 w-4" />
                Perfil
              </button>
              <button
                type="button"
                onClick={lockVault}
                disabled={busy}
                className="flex items-center justify-center gap-2 rounded-lg border border-line px-3 py-2 text-sm text-fg transition hover:border-line-strong hover:text-fg disabled:opacity-50"
              >
                <Lock className="h-4 w-4" />
                Bloquear
              </button>
            </div>
          )}
        </header>

        {error && (
          <div
            role="alert"
            className="flex items-start gap-3 rounded-xl border border-danger/40 bg-danger/10 px-4 py-3 text-sm text-danger"
          >
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span className="min-w-0 flex-1">{error}</span>
            <button
              type="button"
              onClick={() => setError(null)}
              aria-label="Cerrar error"
              className="shrink-0 rounded-md p-1 text-danger/70 transition hover:bg-danger/10 hover:text-danger"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        )}

        {notice && (
          <div
            role="status"
            className="flex items-start gap-3 rounded-xl border border-accent/40 bg-accent/10 px-4 py-3 text-sm text-accent-soft"
          >
            <Check className="mt-0.5 h-4 w-4 shrink-0" />
            <span className="min-w-0 flex-1">{notice}</span>
            <button
              type="button"
              onClick={() => setNotice(null)}
              aria-label="Cerrar aviso"
              className="shrink-0 rounded-md p-1 text-accent-soft/70 transition hover:bg-accent/10 hover:text-accent-soft"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        )}

        {status === null ? (
          <p className="text-sm text-fg-muted">Cargando…</p>
        ) : phrase ? (
          <section className="rounded-2xl border border-line bg-surface p-6">
            <h2 className="text-lg font-semibold">Guardá estas 12 palabras</h2>
            <p className="mt-2 text-sm text-fg-muted">
              Son la única forma de recuperar la clave si olvidás la contraseña.
              Anotálas en papel, en orden y fuera del teléfono. La lista es la
              estándar de BIP-39 (inglés).
            </p>

            <ol className="mt-5 grid grid-cols-2 gap-2 sm:grid-cols-3">
              {phrase.split(/\s+/).map((word, index) => (
                <li
                  key={`${index}-${word}`}
                  className="flex items-center gap-2 rounded-lg border border-line bg-elevated px-3 py-2"
                >
                  <span className="w-5 text-right text-xs text-fg-subtle">
                    {index + 1}
                  </span>
                  <span className="font-mono text-sm text-fg">{word}</span>
                </li>
              ))}
            </ol>

            <p className="mt-4 text-xs text-fg-subtle">
              La frase recupera la clave, no las fotos. Para un respaldo completo
              necesitás una copia de la bóveda.
            </p>

            <button
              type="button"
              onClick={confirmPhrase}
              className="mt-5 inline-flex items-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-medium text-on-accent transition hover:bg-accent-hover"
            >
              <Check className="h-4 w-4" />
              Ya las guardé
            </button>
          </section>
        ) : !unlocked ? (
          restoring ? (
            <section className="rounded-2xl border border-line bg-surface p-6">
              <div className="flex items-center gap-3">
                <div className="flex h-10 w-10 items-center justify-center rounded-lg bg-elevated text-fg">
                  <ArchiveRestore className="h-5 w-5" />
                </div>
                <div className="min-w-0">
                  <h2 className="text-lg font-semibold">Restaurar bóveda</h2>
                  <p className="mt-1 truncate font-mono text-xs text-fg-subtle">
                    {restorePath}
                  </p>
                </div>
              </div>

              <p className="mt-4 text-xs leading-relaxed text-fg-subtle">
                Ingresá la contraseña que usás en Android. El paquete se valida
                antes de escribir nada: si la contraseña es incorrecta o el
                archivo está dañado, no se toca el disco.
              </p>

              <form
                className="mt-5 flex flex-col gap-3"
                onSubmit={(event) => {
                  event.preventDefault();
                  void restoreVault();
                }}
              >
                <label className="flex flex-col gap-1.5 text-sm text-fg">
                  Contraseña de la bóveda
                  <input
                    type="password"
                    value={password}
                    onChange={(event) => setPassword(event.currentTarget.value)}
                    autoComplete="current-password"
                    className="rounded-lg border border-line bg-elevated px-3 py-2 text-fg outline-none transition focus:border-accent/60"
                    placeholder="••••••••"
                  />
                </label>

                <div className="mt-1 flex flex-wrap gap-2">
                  <button
                    type="submit"
                    disabled={busy}
                    className="inline-flex items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-medium text-on-accent transition hover:bg-accent-hover disabled:opacity-60"
                  >
                    <ArchiveRestore className="h-4 w-4" />
                    {busy ? "Restaurando…" : "Restaurar bóveda"}
                  </button>
                  <button
                    type="button"
                    onClick={() => void startRestore()}
                    disabled={busy}
                    className="rounded-lg border border-line px-4 py-2 text-sm text-fg transition hover:border-line-strong hover:text-fg disabled:opacity-50"
                  >
                    Elegir otro
                  </button>
                  <button
                    type="button"
                    onClick={cancelRestore}
                    disabled={busy}
                    className="rounded-lg border border-line px-4 py-2 text-sm text-fg transition hover:border-line-strong hover:text-fg disabled:opacity-50"
                  >
                    Cancelar
                  </button>
                </div>
              </form>
            </section>
          ) : !exists && !canCreate ? (
            <section className="rounded-2xl border border-line bg-surface p-6">
              <div className="flex items-center gap-3">
                <div className="flex h-10 w-10 items-center justify-center rounded-lg bg-elevated text-fg">
                  <ArchiveRestore className="h-5 w-5" />
                </div>
                <div>
                  <h2 className="text-lg font-semibold">Restaurar bóveda</h2>
                  <p className="text-sm text-fg-muted">
                    En escritorio la bóveda se crea en Android. Exportá un
                    paquete completo desde el teléfono y restauralo acá.
                  </p>
                </div>
              </div>

              <p className="mt-4 text-xs leading-relaxed text-fg-subtle">
                Para un equipo nuevo hace falta un paquete <strong>full</strong>:
                incluye las claves, la bóveda y las fotos. Después de restaurar,
                la contraseña sigue siendo la que ya usás en Android.
              </p>

              <button
                type="button"
                onClick={() => void startRestore()}
                disabled={busy}
                className="mt-5 inline-flex items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-medium text-on-accent transition hover:bg-accent-hover disabled:opacity-60"
              >
                <ArchiveRestore className="h-4 w-4" />
                {busy ? "Abriendo…" : "Elegir paquete .zip"}
              </button>
            </section>
          ) : recovering ? (
            <section className="rounded-2xl border border-line bg-surface p-6">
              <div className="flex items-center gap-3">
                <div className="flex h-10 w-10 items-center justify-center rounded-lg bg-elevated text-fg">
                  <Unlock className="h-5 w-5" />
                </div>
                <div>
                  <h2 className="text-lg font-semibold">
                    Recuperar con 12 palabras
                  </h2>
                  <p className="text-sm text-fg-muted">
                    Ingresá la frase de respaldo y elegí una contraseña nueva. La
                    anterior deja de funcionar; la bóveda y las fotos no se
                    recifran.
                  </p>
                </div>
              </div>

              <datalist id="bip39-words">
                {wordlist.map((word) => (
                  <option key={word} value={word} />
                ))}
              </datalist>

              <form
                className="mt-5 flex flex-col gap-4"
                onSubmit={(event) => {
                  event.preventDefault();
                  void recoverVault();
                }}
              >
                <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
                  {words.map((word, index) => (
                    <label
                      key={index}
                      className="flex items-center gap-2 rounded-lg border border-line bg-elevated px-2 py-1.5"
                    >
                      <span className="w-5 text-right text-xs text-fg-subtle">
                        {index + 1}
                      </span>
                      <input
                        value={word}
                        onChange={(event) =>
                          updateWord(index, event.currentTarget.value)
                        }
                        onPaste={pastePhrase}
                        list="bip39-words"
                        autoComplete="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        aria-label={`Palabra ${index + 1}`}
                        className="w-full bg-transparent font-mono text-sm text-fg outline-none"
                        placeholder="palabra"
                      />
                    </label>
                  ))}
                </div>

                <p className="text-xs text-fg-subtle">
                  Podés pegar la frase completa en cualquiera de los campos.
                </p>

                <label className="flex flex-col gap-1.5 text-sm text-fg">
                  Nueva contraseña
                  <input
                    type="password"
                    value={newPassword}
                    onChange={(event) => setNewPassword(event.currentTarget.value)}
                    autoComplete="new-password"
                    className="rounded-lg border border-line bg-elevated px-3 py-2 text-fg outline-none transition focus:border-accent/60"
                    placeholder="••••••••"
                  />
                </label>

                <label className="flex flex-col gap-1.5 text-sm text-fg">
                  Repetir nueva contraseña
                  <input
                    type="password"
                    value={newConfirmation}
                    onChange={(event) =>
                      setNewConfirmation(event.currentTarget.value)
                    }
                    autoComplete="new-password"
                    className="rounded-lg border border-line bg-elevated px-3 py-2 text-fg outline-none transition focus:border-accent/60"
                    placeholder="••••••••"
                  />
                </label>

                <div className="mt-1 flex flex-wrap gap-2">
                  <button
                    type="submit"
                    disabled={busy}
                    className="inline-flex items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-medium text-on-accent transition hover:bg-accent-hover disabled:opacity-60"
                  >
                    {busy ? "Recuperando…" : "Recuperar y cambiar contraseña"}
                  </button>
                  <button
                    type="button"
                    onClick={cancelRecovery}
                    disabled={busy}
                    className="rounded-lg border border-line px-4 py-2 text-sm text-fg transition hover:border-line-strong hover:text-fg disabled:opacity-50"
                  >
                    Volver
                  </button>
                </div>
              </form>
            </section>
          ) : (
            <section className="rounded-2xl border border-line bg-surface p-6">
              <div className="flex items-center gap-3">
                <div className="flex h-10 w-10 items-center justify-center rounded-lg bg-elevated text-fg">
                  {exists ? (
                    <Unlock className="h-5 w-5" />
                  ) : (
                    <Lock className="h-5 w-5" />
                  )}
                </div>
                <div>
                  <h2 className="text-lg font-semibold">
                    {exists ? "Abrir bóveda" : "Crear bóveda"}
                  </h2>
                  <p className="text-sm text-fg-muted">
                    {exists
                      ? "Ingresá tu contraseña para desbloquear los datos."
                      : "Todo se cifra en este dispositivo. No hay servidores ni cuentas."}
                  </p>
                </div>
              </div>

              <form
                className="mt-5 flex flex-col gap-3"
                onSubmit={(event) => {
                  event.preventDefault();
                  if (exists) {
                    void unlockVault();
                  } else {
                    void createVault();
                  }
                }}
              >
                <label className="flex flex-col gap-1.5 text-sm text-fg">
                  Contraseña
                  <input
                    type="password"
                    value={password}
                    onChange={(event) => setPassword(event.currentTarget.value)}
                    autoComplete={exists ? "current-password" : "new-password"}
                    className="rounded-lg border border-line bg-elevated px-3 py-2 text-fg outline-none transition focus:border-accent/60"
                    placeholder="••••••••"
                  />
                </label>

                {!exists && (
                  <label className="flex flex-col gap-1.5 text-sm text-fg">
                    Repetir contraseña
                    <input
                      type="password"
                      value={confirmation}
                      onChange={(event) =>
                        setConfirmation(event.currentTarget.value)
                      }
                      autoComplete="new-password"
                      className="rounded-lg border border-line bg-elevated px-3 py-2 text-fg outline-none transition focus:border-accent/60"
                      placeholder="••••••••"
                    />
                  </label>
                )}

                <button
                  type="submit"
                  disabled={busy}
                  className="mt-1 inline-flex items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-medium text-on-accent transition hover:bg-accent-hover disabled:opacity-60"
                >
                  {busy
                    ? "Procesando…"
                    : exists
                      ? "Abrir bóveda"
                      : "Crear bóveda"}
                </button>
              </form>

              {!exists && (
                <button
                  type="button"
                  onClick={() => void startRestore()}
                  disabled={busy}
                  className="mt-4 inline-flex items-center gap-2 text-sm text-accent-soft transition hover:text-accent-soft disabled:opacity-50"
                >
                  <ArchiveRestore className="h-4 w-4" />
                  Restaurar desde un paquete .zip
                </button>
              )}

              {!exists && devCreate && (
                <p className="mt-3 text-xs text-privacy/80">
                  Build de desarrollo: la creación en escritorio está habilitada
                  solo para pruebas.
                </p>
              )}

              {exists && (
                <button
                  type="button"
                  onClick={startRecovery}
                  className="mt-4 text-sm text-accent-soft transition hover:text-accent-soft"
                >
                  ¿Olvidaste la contraseña? Recuperar con 12 palabras
                </button>
              )}
            </section>
          )
        ) : captureOpen ? (
          <CaptureView
            multiple={captureSessionId !== null}
            onCaptured={handleCaptured}
            onCapturedMany={
              captureSessionId
                ? (infos) => addCapturedToSession(captureSessionId, infos)
                : undefined
            }
            onClose={() => {
              setCaptureOpen(false);
              setCaptureSessionId(null);
            }}
          />
        ) : profileOpen && profile ? (
          <PractitionerProfileView
            profile={profile}
            busy={busy}
            onBack={() => setProfileOpen(false)}
            onSave={saveProfile}
          />
        ) : selectedPatient ? (
          <PatientDetailView
            detail={selectedPatient}
            busy={busy}
            showArchived={showArchived}
            onBack={() => setSelectedPatient(null)}
            onToggleArchived={(value) => {
              setShowArchived(value);
              void openPatient(selectedPatient.patient.id, value);
            }}
            onToggleArchive={toggleArchive}
            onAddNote={addNote}
            onAddPhotos={addPhotosToSession}
            onResolveConflict={resolveConflict}
            onEditBodyZone={openSessionZone}
            onCapturePhotos={
              status?.android ? startSessionCapture : undefined
            }
          />
        ) : (
          <section className="flex flex-col gap-4">
            <div className="rounded-2xl border border-line bg-surface p-6">
              <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
                <div>
                  <h2 className="text-lg font-semibold">Pacientes</h2>
                  <p className="mt-1 text-sm text-fg-muted">
                    {summary
                      ? `${summary.patients} pacientes · ${summary.sessions} sesiones`
                      : "Directorio"}
                  </p>
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onClick={addFromFile}
                    disabled={busy}
                    className="inline-flex items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-medium text-on-accent transition hover:bg-accent-hover disabled:opacity-60"
                  >
                    <Upload className="h-4 w-4" />
                    {busy ? "Procesando…" : "Agregar desde archivo"}
                  </button>
                  <button
                    type="button"
                    onClick={() => void importVault()}
                    disabled={busy}
                    className="inline-flex items-center justify-center gap-2 rounded-lg border border-line px-4 py-2 text-sm text-fg transition hover:border-line-strong hover:text-fg disabled:opacity-60"
                  >
                    <FileArchive className="h-4 w-4" />
                    Importar paquete
                  </button>
                </div>
              </div>

              <input
                value={patientQuery}
                onChange={(event) => setPatientQuery(event.currentTarget.value)}
                placeholder="Buscar por nombre, código, ID o etiqueta"
                className="mt-4 w-full rounded-lg border border-line bg-elevated px-3 py-2 text-sm text-fg outline-none transition focus:border-accent/60"
              />

              <p className="mt-3 text-xs text-fg-subtle">
                Se abre el selector del sistema. La foto se procesa y se guarda
                cifrada; el original no se conserva.
              </p>
            </div>

            {pendingPhotos.length > 0 && (
              <div className="rounded-2xl border border-line bg-surface p-6">
                <div className="flex flex-col gap-5">
                  <div>
                    <p className="text-sm text-fg">
                      {pendingPhotos.length}{" "}
                      {pendingPhotos.length === 1
                        ? "foto lista"
                        : "fotos listas"}{" "}
                      para una sesión nueva
                    </p>
                    <div className="mt-3 grid grid-cols-3 gap-2 sm:grid-cols-4">
                      {pendingPhotos.map(({ info, url, bodyZone }) => (
                        <figure key={info.hash} className="min-w-0">
                          <img
                            src={url}
                            alt="Miniatura de la foto agregada"
                            className="h-24 w-full rounded-lg bg-elevated object-cover"
                          />
                          <figcaption className="mt-1 flex flex-col gap-0.5 text-[10px] text-fg-subtle">
                            <span className="truncate">
                              {info.width}×{info.height}
                            </span>
                            <button
                              type="button"
                              onClick={() =>
                                setZoneTarget({
                                  kind: "pending",
                                  hash: info.hash,
                                  current: bodyZone,
                                })
                              }
                              className="inline-flex items-center gap-1 truncate text-left text-accent-soft/80 transition hover:text-accent-soft"
                            >
                              <MapPin className="h-3 w-3 shrink-0" />
                              {bodyZone ?? "Zona corporal"}
                            </button>
                          </figcaption>
                        </figure>
                      ))}
                    </div>
                    <p className="mt-3 text-xs text-fg-subtle">
                      Se procesan y guardan cifradas; los originales no se
                      conservan.
                    </p>
                  </div>

                  <form
                    className="flex flex-col gap-3"
                    onSubmit={(event) => {
                      event.preventDefault();
                      void savePhoto();
                    }}
                  >
                    <label className="flex flex-col gap-1.5 text-sm text-fg">
                      Asignar a
                      <select
                        value={saveMode}
                        onChange={(event) => {
                          setSaveMode(
                            event.currentTarget.value as "new" | "existing",
                          );
                          setSelectedPatientId("");
                        }}
                        className="rounded-lg border border-line bg-elevated px-3 py-2 text-fg outline-none transition focus:border-accent/60"
                      >
                        <option value="new">Paciente nuevo</option>
                        <option value="existing" disabled={patients.length === 0}>
                          Paciente existente
                        </option>
                      </select>
                    </label>

                    {saveMode === "existing" ? (
                      <label className="flex flex-col gap-1.5 text-sm text-fg">
                        Paciente
                        <select
                          value={selectedPatientId}
                          onChange={(event) =>
                            setSelectedPatientId(event.currentTarget.value)
                          }
                          className="rounded-lg border border-line bg-elevated px-3 py-2 text-fg outline-none transition focus:border-accent/60"
                        >
                          <option value="">Elegí un paciente</option>
                          {patients.map((patient) => (
                            <option key={patient.id} value={patient.id}>
                              {patient.fullName || patient.code} ({patient.code})
                            </option>
                          ))}
                        </select>
                      </label>
                    ) : (
                      <div className="grid gap-3 sm:grid-cols-2">
                        <label className="flex flex-col gap-1.5 text-sm text-fg">
                          Nombre del paciente
                          <input
                            value={patientName}
                            onChange={(event) =>
                              setPatientName(event.currentTarget.value)
                            }
                            autoComplete="off"
                            className="rounded-lg border border-line bg-elevated px-3 py-2 text-fg outline-none transition focus:border-accent/60"
                            placeholder="Ana Gómez"
                          />
                        </label>
                        <label className="flex flex-col gap-1.5 text-sm text-fg">
                          Código (opcional)
                          <input
                            value={patientCode}
                            onChange={(event) =>
                              setPatientCode(event.currentTarget.value)
                            }
                            autoComplete="off"
                            className="rounded-lg border border-line bg-elevated px-3 py-2 font-mono text-fg outline-none transition focus:border-accent/60"
                            placeholder="PAC-#### (automático)"
                          />
                        </label>
                      </div>
                    )}

                    <button
                      type="submit"
                      disabled={busy}
                      className="inline-flex items-center justify-center gap-2 self-start rounded-lg bg-accent px-4 py-2 text-sm font-medium text-on-accent transition hover:bg-accent-hover disabled:opacity-60"
                    >
                      <Check className="h-4 w-4" />
                      {busy
                        ? "Guardando…"
                        : `Guardar ${pendingPhotos.length} ${
                            pendingPhotos.length === 1 ? "foto" : "fotos"
                          } en la bóveda`}
                    </button>
                  </form>
                </div>
              </div>
            )}

            <div className="flex flex-col gap-2">
              {patients.length === 0 ? (
                <div className="flex flex-col items-center gap-3 rounded-2xl border border-line bg-surface px-6 py-10 text-center">
                  <div className="flex h-12 w-12 items-center justify-center rounded-xl bg-elevated text-fg-muted">
                    <Users className="h-6 w-6" />
                  </div>
                  <p className="text-sm text-fg-muted">
                    {patientQuery.trim()
                      ? "No hay pacientes que coincidan con la búsqueda."
                      : "Todavía no hay pacientes. Agregá una foto para crear el primero."}
                  </p>
                </div>
              ) : (
                patients.map((patient) => (
                  <button
                    key={patient.id}
                    type="button"
                    onClick={() => void openPatient(patient.id)}
                    disabled={busy}
                    className="flex items-center justify-between gap-4 rounded-2xl border border-line bg-surface px-5 py-4 text-left transition hover:border-line-strong disabled:opacity-60"
                  >
                    <div className="min-w-0">
                      <div className="truncate font-medium text-fg">
                        {patient.fullName || patient.code}
                      </div>
                      <div className="mt-1 text-xs text-fg-subtle">
                        {patient.code} · {patient.sessions}{" "}
                        {patient.sessions === 1 ? "sesión" : "sesiones"} ·{" "}
                        {patient.photos}{" "}
                        {patient.photos === 1 ? "foto" : "fotos"}
                      </div>
                      {patient.tags.length > 0 && (
                        <div className="mt-1 truncate text-[11px] text-fg-subtle">
                          {patient.tags.join(" · ")}
                        </div>
                      )}
                    </div>
                    <div className="shrink-0 text-right text-xs text-fg-subtle">
                      {patient.lastSessionAt
                        ? formatDate(patient.lastSessionAt)
                        : "Sin sesiones"}
                    </div>
                  </button>
                ))
              )}
            </div>
          </section>
        )}
        <footer className="mt-auto text-xs leading-relaxed text-fg-subtle">
          Los datos no salen del dispositivo. La contraseña y la frase de 12
          palabras no reemplazan una copia de la bóveda.
        </footer>
      </div>

      {exportOpen && (
        <ExportDialog
          busy={busy}
          onClose={() => setExportOpen(false)}
          onExport={(kind) => void exportVault(kind)}
        />
      )}

      {zoneTarget && (
        <BodyMapPicker
          selected={zoneTarget.current}
          onClose={() => setZoneTarget(null)}
          onConfirm={applyZone}
        />
      )}
    </main>
  );
}

export default App;
