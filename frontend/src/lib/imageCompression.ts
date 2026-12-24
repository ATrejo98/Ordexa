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

async function decodeImageSource(file: File): Promise<{
  source: CanvasImageSource;
  width: number;
  height: number;
  cleanup: () => void;
}> {
  if (typeof createImageBitmap === 'function') {
    try {
      const bitmap = await createImageBitmap(file, { imageOrientation: 'from-image' });
      return {
        source: bitmap,
        width: bitmap.width,
        height: bitmap.height,
        cleanup: () => bitmap.close(),
      };
    } catch {
      // fallback to HTMLImageElement below
    }
  }

  const objectUrl = URL.createObjectURL(file);
  const img = await new Promise<HTMLImageElement>((resolve, reject) => {
    const el = new Image();
    el.onload = () => resolve(el);
    el.onerror = () => reject(new Error('No se pudo decodificar la fotografía seleccionada.'));
    el.src = objectUrl;
  });

  return {
    source: img,
    width: img.naturalWidth || img.width,
    height: img.naturalHeight || img.height,
    cleanup: () => URL.revokeObjectURL(objectUrl),
  };
}

/**
 * Redimensiona y comprime fotos tomadas en campo (hasta 1280px en su lado mayor)
 * usando JPEG optimizado (compatible nativo con Excel/OOXML y navegadores móviles),
 * preservando nitidez de series/etiquetas (~120-260 KB).
 */
export async function compressFieldImage(
  file: File,
  opts?: { maxDim?: number; targetBytes?: number; maxHardBytes?: number }
): Promise<CompressedFieldImage> {
  const maxDim = opts?.maxDim ?? 1280;
  const targetBytes = opts?.targetBytes ?? 260 * 1024;
  const maxHardBytes = opts?.maxHardBytes ?? 1_450_000;

  if (!file.type.startsWith('image/') && !/\.(jpe?g|png|webp|heic|heif)$/i.test(file.name)) {
    throw new Error(`El archivo "${file.name}" no parece una imagen válida.`);
  }

  const decoded = await decodeImageSource(file);
  try {
    const { width, height } = computeScaledDimensions(decoded.width, decoded.height, maxDim);
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext('2d');
    if (!ctx) {
      throw new Error('No se pudo inicializar el lienzo de compresión gráfica.');
    }
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(decoded.source, 0, 0, width, height);

    let mimeType = 'image/jpeg';
    let bestBlob = await canvasToBlob(canvas, 'image/jpeg', 0.82);
    if (!bestBlob) {
      mimeType = 'image/png';
      bestBlob = await canvasToBlob(canvas, 'image/png', 0.92);
    }

    if (mimeType === 'image/jpeg' && bestBlob && bestBlob.size > targetBytes) {
      for (const q of [0.7, 0.58]) {
        const nextBlob = await canvasToBlob(canvas, 'image/jpeg', q);
        if (nextBlob && nextBlob.size < bestBlob.size) {
          bestBlob = nextBlob;
        }
        if (bestBlob && bestBlob.size <= targetBytes) break;
      }
    }

    if (!bestBlob) {
      throw new Error(`No se pudo comprimir "${file.name}".`);
    }
    if (bestBlob.size > maxHardBytes) {
      throw new Error(
        `Incluso tras comprimir (${formatBytesCompact(bestBlob.size)}), "${file.name}" supera el límite de 1.4 MB.`
      );
    }

    const baseName = file.name.replace(/\.[^.]+$/, '') || 'evidencia_campo';
    const ext = mimeType === 'image/png' ? 'png' : 'jpg';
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
    decoded.cleanup();
  }
}
