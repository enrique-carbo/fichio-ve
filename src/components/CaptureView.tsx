import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Camera,
  Check,
  RefreshCw,
  RotateCw,
  Timer,
  X,
  Zap,
  ZapOff,
} from "lucide-react";

import type { MediaInfo } from "../types";

const MAX_BASE64_LENGTH = 8 * 1024 * 1024;
const MAX_EDGE = 2048;

type CaptureViewProps = {
  onClose: () => void;
  onCaptured: (info: MediaInfo) => Promise<void>;
  multiple?: boolean;
  onCapturedMany?: (infos: MediaInfo[]) => Promise<void>;
};

type ZoomCapability = {
  min?: number;
  max?: number;
  step?: number;
};

type TrackCapabilities = MediaTrackCapabilities & {
  zoom?: ZoomCapability;
  torch?: boolean;
  focusMode?: string[];
  pointsOfInterest?: unknown;
};

type ImageCaptureLike = {
  takePhoto: () => Promise<Blob>;
};

type ImageCaptureConstructor = new (track: MediaStreamTrack) => ImageCaptureLike;

function stopStream(stream: MediaStream | null) {
  stream?.getTracks().forEach((track) => track.stop());
}

export function CaptureView({
  onClose,
  onCaptured,
  multiple = false,
  onCapturedMany,
}: CaptureViewProps) {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const countdownRef = useRef<number | null>(null);

  const [devices, setDevices] = useState<MediaDeviceInfo[]>([]);
  const [deviceId, setDeviceId] = useState<string>("");
  const [restartKey, setRestartKey] = useState(0);
  const [starting, setStarting] = useState(true);
  const [capturing, setCapturing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const [captured, setCaptured] = useState<MediaInfo[]>([]);
  const [zoomSupported, setZoomSupported] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [torchSupported, setTorchSupported] = useState(false);
  const [torchOn, setTorchOn] = useState(false);
  const [timerOn, setTimerOn] = useState(false);
  const [countdown, setCountdown] = useState<number | null>(null);

  useEffect(() => {
    let active = true;

    async function start() {
      setStarting(true);
      setError(null);
      setTorchOn(false);
      setZoom(1);

      stopStream(streamRef.current);
      streamRef.current = null;

      if (!navigator.mediaDevices?.getUserMedia) {
        setStarting(false);
        setError("Este dispositivo no expone una cámara al WebView.");
        return;
      }

      try {
        const stream = await navigator.mediaDevices.getUserMedia({
          audio: false,
          video: {
            ...(deviceId
              ? { deviceId: { exact: deviceId } }
              : { facingMode: { ideal: "environment" } }),
            width: { ideal: 1920 },
            height: { ideal: 1080 },
            frameRate: { ideal: 30 },
          },
        });

        if (!active) {
          stopStream(stream);
          return;
        }

        streamRef.current = stream;
        if (videoRef.current) {
          videoRef.current.srcObject = stream;
          await videoRef.current.play().catch(() => undefined);
        }

        const track = stream.getVideoTracks()[0];
        const caps = (track?.getCapabilities?.() ?? {}) as TrackCapabilities;
        setZoomSupported(Boolean(caps.zoom));
        setTorchSupported(Boolean(caps.torch));

        if (caps.focusMode?.includes("continuous")) {
          await track
            .applyConstraints({
              advanced: [{ focusMode: "continuous" }],
            } as unknown as MediaTrackConstraints)
            .catch(() => undefined);
        }

        const all = await navigator.mediaDevices.enumerateDevices();
        if (active) {
          setDevices(all.filter((device) => device.kind === "videoinput"));
        }
      } catch (cause) {
        if (active) {
          setError(
            `No se pudo abrir la cámara: ${String(cause)}. Revisá el permiso de cámara.`,
          );
        }
      } finally {
        if (active) setStarting(false);
      }
    }

    void start();

    return () => {
      active = false;
      stopStream(streamRef.current);
      streamRef.current = null;
      if (videoRef.current) videoRef.current.srcObject = null;
    };
  }, [deviceId, restartKey]);

  useEffect(() => {
    function onVisibility() {
      if (document.hidden) {
        stopStream(streamRef.current);
        streamRef.current = null;
        setTorchOn(false);
      }
    }

    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, []);

  useEffect(() => {
    return () => {
      if (countdownRef.current !== null) {
        window.clearInterval(countdownRef.current);
      }
    };
  }, []);

  async function applyAdvanced(constraint: Record<string, unknown>) {
    const track = streamRef.current?.getVideoTracks()[0];
    if (!track) return;

    try {
      await track.applyConstraints({
        advanced: [constraint],
      } as unknown as MediaTrackConstraints);
    } catch {
      // El driver puede reportar la capacidad y rechazar el constraint.
    }
  }

  async function changeZoom(value: number) {
    setZoom(value);
    await applyAdvanced({ zoom: value });
  }

  async function toggleTorch() {
    const next = !torchOn;
    setTorchOn(next);
    await applyAdvanced({ torch: next });
  }

  function drawFrame(source: CanvasImageSource, width: number, height: number) {
    const canvas = canvasRef.current;
    if (!canvas || width <= 0 || height <= 0) return null;

    const angle = ((screen.orientation?.angle ?? 0) % 360 + 360) % 360;
    const scale = Math.min(1, MAX_EDGE / Math.max(width, height));
    const drawWidth = Math.max(1, Math.round(width * scale));
    const drawHeight = Math.max(1, Math.round(height * scale));
    const rotated = angle === 90 || angle === 270;

    canvas.width = rotated ? drawHeight : drawWidth;
    canvas.height = rotated ? drawWidth : drawHeight;

    const context = canvas.getContext("2d");
    if (!context) return null;

    context.save();
    context.translate(canvas.width / 2, canvas.height / 2);
    context.rotate((angle * Math.PI) / 180);
    context.drawImage(source, -drawWidth / 2, -drawHeight / 2, drawWidth, drawHeight);
    context.restore();

    return canvas.toDataURL("image/jpeg", 0.92);
  }

  async function captureNow() {
    if (capturing || preview) return;

    const video = videoRef.current;
    const track = streamRef.current?.getVideoTracks()[0];
    if (!video || !track) {
      setError("La cámara todavía no está lista.");
      return;
    }

    setCapturing(true);
    setError(null);

    try {
      const ImageCaptureCtor = (
        window as unknown as { ImageCapture?: ImageCaptureConstructor }
      ).ImageCapture;

      let dataUrl: string | null = null;
      let bitmap: ImageBitmap | null = null;

      if (ImageCaptureCtor) {
        try {
          const imageCapture = new ImageCaptureCtor(track);
          const blob = await imageCapture.takePhoto();
          bitmap = await createImageBitmap(blob);
          stopStream(streamRef.current);
          streamRef.current = null;
          dataUrl = drawFrame(bitmap, bitmap.width, bitmap.height);
        } catch {
          bitmap = null;
        }
      }

      if (!dataUrl) {
        dataUrl = drawFrame(video, video.videoWidth, video.videoHeight);
        stopStream(streamRef.current);
        streamRef.current = null;
      }

      bitmap?.close();

      if (!dataUrl) {
        setError("No se pudo obtener la imagen de la cámara.");
        return;
      }

      setPreview(dataUrl);
    } catch (cause) {
      setError(`No se pudo capturar: ${String(cause)}`);
    } finally {
      setCapturing(false);
      setCountdown(null);
      setTorchOn(false);
    }
  }

  function startTimer() {
    if (countdown !== null || preview || capturing) return;

    let remaining = 2;
    setCountdown(remaining);
    countdownRef.current = window.setInterval(() => {
      remaining -= 1;
      if (remaining <= 0) {
        if (countdownRef.current !== null) {
          window.clearInterval(countdownRef.current);
          countdownRef.current = null;
        }
        setCountdown(null);
        void captureNow();
      } else {
        setCountdown(remaining);
      }
    }, 1000);
  }

  function rotatePreview() {
    if (!preview) return;

    const image = new Image();
    image.onload = () => {
      const canvas = canvasRef.current;
      if (!canvas) return;

      canvas.width = image.height;
      canvas.height = image.width;
      const context = canvas.getContext("2d");
      if (!context) return;

      context.translate(canvas.width / 2, canvas.height / 2);
      context.rotate(Math.PI / 2);
      context.drawImage(image, -image.width / 2, -image.height / 2);
      setPreview(canvas.toDataURL("image/jpeg", 0.92));
    };
    image.src = preview;
  }

  function retry() {
    setPreview(null);
    setRestartKey((value) => value + 1);
  }

  async function confirm() {
    if (!preview || saving) return;

    const data = preview.split(",")[1] ?? "";
    if (!data) {
      setError("La captura no tiene datos.");
      return;
    }
    if (data.length > MAX_BASE64_LENGTH) {
      setError("La captura supera el tamaño máximo. Probá con menos zoom.");
      return;
    }

    setSaving(true);
    setError(null);
    try {
      const info = await invoke<MediaInfo>("ingest_capture_base64", { data });

      if (multiple) {
        setCaptured((current) => [...current, info]);
        setPreview(null);
        setRestartKey((value) => value + 1);
        return;
      }

      await onCaptured(info);
      onClose();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSaving(false);
    }
  }

  async function finish() {
    if (!onCapturedMany || captured.length === 0 || saving) return;

    stopStream(streamRef.current);
    streamRef.current = null;
    setSaving(true);
    setError(null);

    try {
      await onCapturedMany(captured);
      onClose();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSaving(false);
    }
  }

  function close() {
    if (multiple && captured.length > 0) {
      void finish();
      return;
    }

    stopStream(streamRef.current);
    streamRef.current = null;
    onClose();
  }

  return (
    <div className="fixed inset-0 z-50 flex flex-col bg-black text-zinc-100">
      <canvas ref={canvasRef} className="hidden" />
      <header className="flex items-center justify-between gap-3 px-4 pt-safe-capture pb-3">
        <div className="flex min-w-0 items-center gap-2">
          <Camera className="h-5 w-5 shrink-0 text-emerald-400" />
          <span className="truncate text-sm font-medium">
            {multiple ? "Capturar para la sesión" : "Capturar foto clínica"}
          </span>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          {multiple && captured.length > 0 && !preview && (
            <button
              type="button"
              onClick={() => void finish()}
              disabled={saving}
              className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-500 px-2.5 py-1.5 text-xs font-medium text-zinc-950 transition hover:bg-emerald-400 disabled:opacity-50"
            >
              <Check className="h-3.5 w-3.5" />
              {saving ? "Guardando…" : `Guardar ${captured.length}`}
            </button>
          )}
          <button
            type="button"
            onClick={close}
            aria-label={
              multiple && captured.length > 0
                ? "Guardar y cerrar cámara"
                : "Cerrar cámara"
            }
            className="rounded-lg border border-zinc-700 p-2 text-zinc-300 transition hover:border-zinc-500 hover:text-zinc-100"
          >
            <X className="h-5 w-5" />
          </button>
        </div>
      </header>

      <div className="relative flex flex-1 items-center justify-center overflow-hidden">
        {preview ? (
          <img
            src={preview}
            alt="Vista previa de la captura"
            className="max-h-full max-w-full object-contain"
          />
        ) : (
          <video
            ref={videoRef}
            playsInline
            muted
            autoPlay
            className="max-h-full max-w-full object-contain"
          />
        )}

        {countdown !== null && (
          <div className="absolute inset-0 flex items-center justify-center bg-black/30">
            <span className="text-7xl font-semibold text-white drop-shadow-lg">
              {countdown}
            </span>
          </div>
        )}

        {starting && !preview && (
          <p className="absolute text-sm text-zinc-400">Iniciando cámara…</p>
        )}
      </div>

      <div className="flex flex-col gap-3 border-t border-zinc-800 bg-zinc-950/90 px-4 pt-4 pb-safe-capture">
        {multiple && (
          <p className="text-center text-xs text-zinc-500">
            {captured.length === 0
              ? "Podés tomar varias fotos; se guardan juntas al terminar."
              : `${captured.length} ${
                  captured.length === 1 ? "foto lista" : "fotos listas"
                } para guardar.`}
          </p>
        )}
        {error && (
          <p className="rounded-lg border border-red-900/60 bg-red-950/40 px-3 py-2 text-xs text-red-200">
            {error}
          </p>
        )}

        {preview ? (
          <div className="flex flex-wrap items-center justify-center gap-3">
            <button
              type="button"
              onClick={rotatePreview}
              disabled={saving}
              className="inline-flex items-center gap-2 rounded-lg border border-zinc-700 px-3 py-2 text-sm text-zinc-300 transition hover:border-zinc-500 hover:text-zinc-100 disabled:opacity-50"
            >
              <RotateCw className="h-4 w-4" />
              Rotar 90°
            </button>
            <button
              type="button"
              onClick={retry}
              disabled={saving}
              className="inline-flex items-center gap-2 rounded-lg border border-zinc-700 px-3 py-2 text-sm text-zinc-300 transition hover:border-zinc-500 hover:text-zinc-100 disabled:opacity-50"
            >
              <RefreshCw className="h-4 w-4" />
              Repetir
            </button>
            <button
              type="button"
              onClick={() => void confirm()}
              disabled={saving}
              className="inline-flex items-center gap-2 rounded-lg bg-emerald-500 px-4 py-2 text-sm font-medium text-zinc-950 transition hover:bg-emerald-400 disabled:opacity-50"
            >
              <Check className="h-4 w-4" />
              {saving
                ? "Guardando…"
                : multiple
                  ? "Usar y seguir"
                  : "Usar esta foto"}
            </button>
          </div>
        ) : (
          <>
            <div className="flex flex-wrap items-center justify-center gap-2">
              {devices.length > 1 && (
                <select
                  value={deviceId}
                  onChange={(event) => setDeviceId(event.currentTarget.value)}
                  className="max-w-44 rounded-lg border border-zinc-700 bg-zinc-900 px-2 py-1.5 text-xs text-zinc-200"
                  aria-label="Elegir cámara"
                >
                  <option value="">Cámara predeterminada</option>
                  {devices.map((device, index) => (
                    <option key={device.deviceId} value={device.deviceId}>
                      {device.label || `Cámara ${index + 1}`}
                    </option>
                  ))}
                </select>
              )}

              {zoomSupported && (
                <div className="flex overflow-hidden rounded-lg border border-zinc-700">
                  {[1, 2].map((value) => (
                    <button
                      key={value}
                      type="button"
                      onClick={() => void changeZoom(value)}
                      className={`px-3 py-1.5 text-xs transition ${
                        zoom === value
                          ? "bg-emerald-500 text-zinc-950"
                          : "text-zinc-300 hover:bg-zinc-800"
                      }`}
                    >
                      {value}×
                    </button>
                  ))}
                </div>
              )}

              {torchSupported && (
                <button
                  type="button"
                  onClick={() => void toggleTorch()}
                  aria-label={torchOn ? "Apagar linterna" : "Encender linterna"}
                  className={`rounded-lg border p-2 transition ${
                    torchOn
                      ? "border-amber-500 bg-amber-500/20 text-amber-300"
                      : "border-zinc-700 text-zinc-300 hover:border-zinc-500"
                  }`}
                >
                  {torchOn ? (
                    <Zap className="h-4 w-4" />
                  ) : (
                    <ZapOff className="h-4 w-4" />
                  )}
                </button>
              )}

              <button
                type="button"
                onClick={() => setTimerOn((value) => !value)}
                aria-pressed={timerOn}
                className={`inline-flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs transition ${
                  timerOn
                    ? "border-emerald-500 bg-emerald-500/20 text-emerald-300"
                    : "border-zinc-700 text-zinc-300 hover:border-zinc-500"
                }`}
              >
                <Timer className="h-4 w-4" />
                2 s
              </button>
            </div>

            <div className="flex justify-center">
              <button
                type="button"
                onClick={() => (timerOn ? startTimer() : void captureNow())}
                disabled={starting || capturing || countdown !== null}
                aria-label="Tomar foto"
                className="flex h-16 w-16 items-center justify-center rounded-full border-4 border-white bg-emerald-500 text-zinc-950 transition hover:bg-emerald-400 disabled:opacity-40"
              >
                <Camera className="h-7 w-7" />
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
