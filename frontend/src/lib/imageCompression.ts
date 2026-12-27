export interface CompressedFieldImage {
  blob: Blob;
  previewUrl: string;
  filename: string;
  mimeType: string;
  width: number;
  height: number;
  originalSizeBytes: number;
  compressedSizeBytes: number;
  savedPct: number;
}

export const MAX_RAW_INPUT_IMAGE_BYTES = 25 * 1024 * 1024;
export const MAX_SOURCE_IMAGE_PIXELS = 64_000_000;
const IMAGE_DECODE_TIMEOUT_MS = 12_000;

function createAbortError(message = 'Procesamiento de imagen cancelado.'): Error {
  const err = new Error(message);
  err.name = 'AbortError';
  return err;
}

export function isImageProcessingAbortError(err: unknown): boolean {
  return Boolean(
    err &&
      typeof err === 'object' &&
      ('name' in err ? (err as { name?: string }).name === 'AbortError' : false)
  );
}

export function revokeCompressedPreviewUrls(items: ReadonlyArray<{ previewUrl?: string | null }>): void {
  for (const item of items) {
    if (!item?.previewUrl) continue;
    try {
      URL.revokeObjectURL(item.previewUrl);
    } catch {
      // ignore
    }
  }
}

export function computeScaledDimensions(
  origWidth: number,
  origHeight: number,
  maxDim = 1280
): { width: number; height: number } {
  if (origWidth <= 0 || origHeight <= 0 || maxDim <= 0) {
    return { width: 1, height: 1 };
  }
  const longest = Math.max(origWidth, origHeight);
  const scale = Math.min(1, maxDim / longest);
  return {
    width: Math.max(1, Math.round(origWidth * scale)),
    height: Math.max(1, Math.round(origHeight * scale)),
  };
}

export function formatBytesCompact(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${Math.round(kb)} KB`;
  return `${(kb / 1024).toFixed(2)} MB`;
}

function canvasToBlob(canvas: HTMLCanvasElement, mime: string, quality: number): Promise<Blob | null> {
  return new Promise((resolve) => {
    canvas.toBlob((b) => resolve(b), mime, quality);
  });
}

export interface CompressionFormatSpec {
  mimeType: 'image/webp' | 'image/jpeg' | 'image/png';
  ext: 'webp' | 'jpg' | 'png';
  qualities: readonly number[];
  targetBytes: number;
}

export const WEBP_COMPRESSION_SPEC: CompressionFormatSpec = {
  mimeType: 'image/webp',
  ext: 'webp',
  qualities: [0.8, 0.72, 0.64],
  targetBytes: 185 * 1024,
};

export const JPEG_COMPRESSION_SPEC: CompressionFormatSpec = {
  mimeType: 'image/jpeg',
  ext: 'jpg',
  qualities: [0.82, 0.7, 0.58],
  targetBytes: 260 * 1024,
};

export type BlobEncoder = (mime: string, quality: number) => Promise<Blob | null>;

/**
 * Codifica usando WebP como primera opción (menor peso con mejor nitidez).
 * Si el navegador no soporta codificar WebP real en `<canvas>` (p. ej. Safari
 * antiguo que devuelve silently `image/png` o `null`), cae limpiamente a JPEG.
 */
export async function encodeWithQualityLadder(
  encode: BlobEncoder,
  opts?: { targetBytes?: number; signal?: AbortSignal }
): Promise<{ blob: Blob; mimeType: 'image/webp' | 'image/jpeg' | 'image/png'; ext: 'webp' | 'jpg' | 'png' }> {
  const ensureNotAborted = () => {
    if (opts?.signal?.aborted) {
      throw createAbortError();
    }
  };

  const tryLadder = async (
    spec: CompressionFormatSpec
  ): Promise<Blob | null> => {
    const goal = opts?.targetBytes ?? spec.targetBytes;
    let best: Blob | null = null;
    for (const q of spec.qualities) {
      ensureNotAborted();
      const candidate = await encode(spec.mimeType, q);
      ensureNotAborted();
      // Algunos navegadores ignoran `image/webp` y retornan PNG gigante sin compresión.
      if (!candidate || candidate.type !== spec.mimeType) {
        return best;
      }
      if (!best || candidate.size < best.size) {
        best = candidate;
      }
      if (best.size <= goal) break;
    }
    return best;
  };

  ensureNotAborted();
  const webpBlob = await tryLadder(WEBP_COMPRESSION_SPEC);
  if (webpBlob) {
    return { blob: webpBlob, mimeType: 'image/webp', ext: 'webp' };
  }

  ensureNotAborted();
  const jpegBlob = await tryLadder(JPEG_COMPRESSION_SPEC);
  if (jpegBlob) {
    return { blob: jpegBlob, mimeType: 'image/jpeg', ext: 'jpg' };
  }

  ensureNotAborted();
  const pngBlob = await encode('image/png', 0.92);
  ensureNotAborted();
  if (!pngBlob) {
    throw new Error('El navegador no pudo generar la imagen comprimida.');
  }
  return { blob: pngBlob, mimeType: 'image/png', ext: 'png' };
}

function drawResizedToCanvas(
  source: CanvasImageSource,
  origWidth: number,
  origHeight: number,
  targetWidth: number,
  targetHeight: number
): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  canvas.width = targetWidth;
  canvas.height = targetHeight;
  try {
    const ctx = canvas.getContext('2d');
    if (!ctx) {
      throw new Error('No se pudo inicializar el lienzo de compresión gráfica.');
    }
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = 'high';

    // Downscale progresivo (tope 2x final) cuando la cámara entrega sensores muy grandes (12–48 MP)
    // para conservar mayor nitidez de series/etiquetas sin aumentar el peso final.
    if (origWidth > targetWidth * 2 && origHeight > targetHeight * 2) {
      const stepCanvas = document.createElement('canvas');
      stepCanvas.width = targetWidth * 2;
      stepCanvas.height = targetHeight * 2;
      try {
        const stepCtx = stepCanvas.getContext('2d');
        if (stepCtx) {
          stepCtx.imageSmoothingEnabled = true;
          stepCtx.imageSmoothingQuality = 'high';
          stepCtx.drawImage(source, 0, 0, stepCanvas.width, stepCanvas.height);
          ctx.drawImage(stepCanvas, 0, 0, targetWidth, targetHeight);
          return canvas;
        }
      } finally {
        stepCanvas.width = 0;
        stepCanvas.height = 0;
      }
    }

    ctx.drawImage(source, 0, 0, targetWidth, targetHeight);
    return canvas;
  } catch (err) {
    canvas.width = 0;
    canvas.height = 0;
    throw err;
  }
}

async function decodeImageSource(
  file: File,
  signal?: AbortSignal
): Promise<{
  source: CanvasImageSource;
  width: number;
  height: number;
  cleanup: () => void;
}> {
  if (signal?.aborted) {
    throw createAbortError();
  }

  if (typeof createImageBitmap === 'function') {
    try {
      const bitmap = await createImageBitmap(file, { imageOrientation: 'from-image' });
      if (signal?.aborted) {
        bitmap.close();
        throw createAbortError();
      }
      return {
        source: bitmap,
        width: bitmap.width,
        height: bitmap.height,
        cleanup: () => bitmap.close(),
      };
    } catch (err) {
      if (isImageProcessingAbortError(err)) throw err;
      // fallback to HTMLImageElement below
    }
  }

  const objectUrl = URL.createObjectURL(file);
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      let settled = false;
      const onAbort = () => {
        if (settled) return;
        settled = true;
        cleanupListeners();
        reject(createAbortError());
      };
      const timer = window.setTimeout(() => {
        if (settled) return;
        settled = true;
        cleanupListeners();
        reject(new Error('Tiempo de espera agotado al decodificar la fotografía.'));
      }, IMAGE_DECODE_TIMEOUT_MS);
      const cleanupListeners = () => {
        window.clearTimeout(timer);
        signal?.removeEventListener('abort', onAbort);
        el.onload = null;
        el.onerror = null;
      };
      if (signal) {
        if (signal.aborted) {
          onAbort();
          return;
        }
        signal.addEventListener('abort', onAbort, { once: true });
      }
      el.onload = () => {
        if (settled) return;
        settled = true;
        cleanupListeners();
        resolve(el);
      };
      el.onerror = () => {
        if (settled) return;
        settled = true;
        cleanupListeners();
        reject(new Error('No se pudo decodificar la fotografía seleccionada.'));
      };
      el.src = objectUrl;
    });

    return {
      source: img,
      width: img.naturalWidth || img.width,
      height: img.naturalHeight || img.height,
      cleanup: () => URL.revokeObjectURL(objectUrl),
    };
  } catch (err) {
    URL.revokeObjectURL(objectUrl);
    throw err;
  }
}

/**
 * Redimensiona y comprime fotos tomadas en campo (hasta 1280px en su lado mayor)
 * priorizando WebP (~25-35% más liviano que JPEG manteniendo nitidez) con respaldo
 * automático a JPEG en navegadores sin codificador WebP.
 */
export async function compressFieldImage(
  file: File,
  opts?: {
    maxDim?: number;
    targetBytes?: number;
    maxHardBytes?: number;
    maxInputBytes?: number;
    maxSourcePixels?: number;
    signal?: AbortSignal;
  }
): Promise<CompressedFieldImage> {
  if (opts?.signal?.aborted) {
    throw createAbortError();
  }

  const maxDim = Math.min(Math.max(64, opts?.maxDim ?? 1280), 2560);
  const maxHardBytes = opts?.maxHardBytes ?? 1_450_000;
  const maxInputBytes = opts?.maxInputBytes ?? MAX_RAW_INPUT_IMAGE_BYTES;
  const maxSourcePixels = opts?.maxSourcePixels ?? MAX_SOURCE_IMAGE_PIXELS;

  if (!file.type.startsWith('image/') && !/\.(jpe?g|png|webp|heic|heif)$/i.test(file.name)) {
    throw new Error(`El archivo "${file.name}" no parece una imagen válida.`);
  }
  if (file.size <= 0) {
    throw new Error(`El archivo "${file.name}" está vacío.`);
  }
  if (file.size > maxInputBytes) {
    throw new Error(
      `La fotografía "${file.name}" (${formatBytesCompact(file.size)}) excede el máximo permitido de ${formatBytesCompact(maxInputBytes)}.`
    );
  }

  const decoded = await decodeImageSource(file, opts?.signal);
  try {
    if (opts?.signal?.aborted) {
      throw createAbortError();
    }
    const sourcePixels = decoded.width * decoded.height;
    if (sourcePixels > maxSourcePixels) {
      throw new Error(
        `La resolución de "${file.name}" (${decoded.width}×${decoded.height} px) supera el límite seguro del dispositivo.`
      );
    }

    const { width, height } = computeScaledDimensions(decoded.width, decoded.height, maxDim);
    const canvas = drawResizedToCanvas(decoded.source, decoded.width, decoded.height, width, height);
    try {
      const { blob: bestBlob, mimeType, ext } = await encodeWithQualityLadder(
        (mime, q) => canvasToBlob(canvas, mime, q),
        {
          targetBytes: opts?.targetBytes,
          signal: opts?.signal,
        }
      );

      if (opts?.signal?.aborted) {
        throw createAbortError();
      }
      if (bestBlob.size > maxHardBytes) {
        throw new Error(
          `Incluso tras comprimir (${formatBytesCompact(bestBlob.size)}), "${file.name}" supera el límite de 1.4 MB.`
        );
      }

      const baseName = file.name.replace(/\.[^.]+$/, '') || 'evidencia_campo';
      const previewUrl = URL.createObjectURL(bestBlob);
      const savedPct =
        file.size > 0
          ? Math.max(0, Math.round(((file.size - bestBlob.size) / file.size) * 100))
          : 0;

      return {
        blob: bestBlob,
        previewUrl,
        filename: `${baseName}.${ext}`,
        mimeType,
        width,
        height,
        originalSizeBytes: file.size,
        compressedSizeBytes: bestBlob.size,
        savedPct,
      };
    } finally {
      canvas.width = 0;
      canvas.height = 0;
    }
  } finally {
    decoded.cleanup();
  }
}
