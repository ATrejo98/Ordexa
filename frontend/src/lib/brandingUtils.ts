export const REQUIRED_BRAND_LOGO_DIM = 512;
export const BRAND_LOGO_MAX_BYTES = 2 * 1024 * 1024;
export const BRAND_LOGO_PWA_192_DIM = 192;
export const DEFAULT_ORDEXA_FALLBACK_ICON = '/ordexa-icon-192.png';

export interface BrandLogoMetaCheckResult {
  ok: boolean;
  error?: string;
}

export interface PreparedBrandLogoUpload {
  file: File;
  icon192Blob: Blob | null;
  iconMaskable512Blob: Blob | null;
  width: number;
  height: number;
  previewDataUrl: string;
}

export function isAllowedPngMeta(
  fileName: string,
  mimeType: string,
  sizeBytes: number,
  width: number,
  height: number
): BrandLogoMetaCheckResult {
  const lowerName = fileName.trim().toLowerCase();
  const lowerMime = mimeType.trim().toLowerCase();
  const looksLikePng = lowerName.endsWith('.png') || lowerMime === 'image/png';
  if (!looksLikePng) {
    return {
      ok: false,
      error: 'Formato inválido: selecciona únicamente una imagen PNG (.png).',
    };
  }
  if (sizeBytes <= 0) {
    return { ok: false, error: 'El archivo seleccionado está vacío.' };
  }
  if (sizeBytes > BRAND_LOGO_MAX_BYTES) {
    const mb = (sizeBytes / (1024 * 1024)).toFixed(2);
    return {
      ok: false,
      error: `La imagen pesa ${mb} MB y supera el máximo permitido de 2.00 MB.`,
    };
  }
  if (width !== REQUIRED_BRAND_LOGO_DIM || height !== REQUIRED_BRAND_LOGO_DIM) {
    return {
      ok: false,
      error: `Tamaño inválido: se requiere exactamente ${REQUIRED_BRAND_LOGO_DIM} × ${REQUIRED_BRAND_LOGO_DIM} px (tu imagen mide ${width} × ${height} px).`,
    };
  }
  return { ok: true };
}

export function formatLogoBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function buildHeadBrandingHrefs(
  versionTag?: string | null,
  hasCustomLogo = true
): {
  tabIconHref: string;
  appleTouchHref: string;
  manifestHref: string;
} {
  const v = encodeURIComponent((versionTag || 'ordexa-default-v1').trim() || 'ordexa-default-v1');
  if (!hasCustomLogo) {
    return {
      tabIconHref: `${DEFAULT_ORDEXA_FALLBACK_ICON}?v=${v}`,
      appleTouchHref: `${DEFAULT_ORDEXA_FALLBACK_ICON}?v=${v}`,
      manifestHref: `/manifest.webmanifest?v=${v}`,
    };
  }
  return {
    tabIconHref: `/api/branding/icon/tab.png?v=${v}`,
    appleTouchHref: `/api/branding/icon/192.png?v=${v}`,
    manifestHref: `/manifest.webmanifest?v=${v}`,
  };
}

function canvasToPngBlob(canvas: HTMLCanvasElement): Promise<Blob | null> {
  return new Promise((resolve) => {
    canvas.toBlob((blob) => resolve(blob), 'image/png');
  });
}

async function readImageDimensions(file: File): Promise<{
  width: number;
  height: number;
  drawSource: CanvasImageSource;
  cleanup: () => void;
}> {
  if (typeof createImageBitmap === 'function') {
    const bmp = await createImageBitmap(file);
    return {
      width: bmp.width,
      height: bmp.height,
      drawSource: bmp,
      cleanup: () => bmp.close(),
    };
  }
  const objectUrl = URL.createObjectURL(file);
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      const cleanupHandlers = () => {
        el.onload = null;
        el.onerror = null;
      };
      el.onload = () => {
        cleanupHandlers();
        resolve(el);
      };
      el.onerror = () => {
        cleanupHandlers();
        reject(new Error('No se pudo decodificar la imagen PNG.'));
      };
      el.src = objectUrl;
    });
    return {
      width: img.naturalWidth,
      height: img.naturalHeight,
      drawSource: img,
      cleanup: () => URL.revokeObjectURL(objectUrl),
    };
  } catch (err) {
    URL.revokeObjectURL(objectUrl);
    throw err;
  }
}

export async function prepareBrandLogoUpload(file: File): Promise<PreparedBrandLogoUpload> {
  const headBytes = new Uint8Array(await file.slice(0, 8).arrayBuffer());
  const isPngSig =
    headBytes.length === 8 &&
    headBytes[0] === 0x89 &&
    headBytes[1] === 0x50 &&
    headBytes[2] === 0x4e &&
    headBytes[3] === 0x47 &&
    headBytes[4] === 0x0d &&
    headBytes[5] === 0x0a &&
    headBytes[6] === 0x1a &&
    headBytes[7] === 0x0a;

  if (!isPngSig) {
    throw new Error('El archivo no es una imagen PNG real (.png).');
  }

  const decoded = await readImageDimensions(file);
  try {
    const check = isAllowedPngMeta(
      file.name,
      file.type,
      file.size,
      decoded.width,
      decoded.height
    );
    if (!check.ok) {
      throw new Error(check.error || 'Imagen PNG inválida.');
    }

    const canvas192 = document.createElement('canvas');
    canvas192.width = BRAND_LOGO_PWA_192_DIM;
    canvas192.height = BRAND_LOGO_PWA_192_DIM;
    let icon192Blob: Blob | null = null;
    try {
      const ctx192 = canvas192.getContext('2d');
      if (ctx192) {
        ctx192.imageSmoothingEnabled = true;
        ctx192.imageSmoothingQuality = 'high';
        ctx192.clearRect(0, 0, BRAND_LOGO_PWA_192_DIM, BRAND_LOGO_PWA_192_DIM);
        ctx192.drawImage(decoded.drawSource, 0, 0, BRAND_LOGO_PWA_192_DIM, BRAND_LOGO_PWA_192_DIM);
        icon192Blob = await canvasToPngBlob(canvas192);
      }
    } finally {
      canvas192.width = 0;
      canvas192.height = 0;
    }

    // Variante maskable 512x512 con zona segura del 80% sobre fondo oscuro uniforme
    const canvasMask = document.createElement('canvas');
    canvasMask.width = REQUIRED_BRAND_LOGO_DIM;
    canvasMask.height = REQUIRED_BRAND_LOGO_DIM;
    let iconMaskable512Blob: Blob | null = null;
    try {
      const ctxMask = canvasMask.getContext('2d');
      if (ctxMask) {
        ctxMask.imageSmoothingEnabled = true;
        ctxMask.imageSmoothingQuality = 'high';
        ctxMask.fillStyle = '#060a14';
        ctxMask.fillRect(0, 0, REQUIRED_BRAND_LOGO_DIM, REQUIRED_BRAND_LOGO_DIM);
        const safeSize = Math.round(REQUIRED_BRAND_LOGO_DIM * 0.78);
        const pad = Math.round((REQUIRED_BRAND_LOGO_DIM - safeSize) / 2);
        ctxMask.drawImage(decoded.drawSource, pad, pad, safeSize, safeSize);
        iconMaskable512Blob = await canvasToPngBlob(canvasMask);
      }
    } finally {
      canvasMask.width = 0;
      canvasMask.height = 0;
    }

    const previewDataUrl = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(typeof reader.result === 'string' ? reader.result : '');
      reader.onerror = () => reject(new Error('No se pudo leer vista previa local del PNG.'));
      reader.readAsDataURL(file);
    });

    return {
      file,
      icon192Blob,
      iconMaskable512Blob,
      width: decoded.width,
      height: decoded.height,
      previewDataUrl,
    };
  } finally {
    decoded.cleanup();
  }
}
