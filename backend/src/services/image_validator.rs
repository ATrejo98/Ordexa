use axum::http::StatusCode;
use sha2::{Digest, Sha256};

pub const CHECKLIST_IMAGE_MAX_BYTES: usize = 1_572_864; // 1.5 MiB por anexo comprimido
pub const CHECKLIST_IMAGE_MAX_DIM: u32 = 4096;

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedChecklistImage {
    pub mime_type: String,
    pub width_px: i32,
    pub height_px: i32,
    pub file_size_bytes: i32,
    pub sha256_hex: String,
}

fn validate_dims(width: u32, height: u32, label: &str) -> Result<(), (StatusCode, String)> {
    if width == 0
        || height == 0
        || width > CHECKLIST_IMAGE_MAX_DIM
        || height > CHECKLIST_IMAGE_MAX_DIM
    {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "Dimensiones inválidas en {} ({}x{} px; máximo permitido {}x{} px).",
                label, width, height, CHECKLIST_IMAGE_MAX_DIM, CHECKLIST_IMAGE_MAX_DIM
            ),
        ));
    }
    Ok(())
}

fn parse_png_dims(bytes: &[u8], label: &str) -> Result<(u32, u32), (StatusCode, String)> {
    if bytes.len() < 33 || bytes[..8] != PNG_SIGNATURE {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Cabecera PNG inválida en {}.", label),
        ));
    }
    let ihdr_len = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    if ihdr_len != 13 || &bytes[12..16] != b"IHDR" {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Bloque IHDR PNG inválido en {}.", label),
        ));
    }
    let expected_crc = u32::from_be_bytes([bytes[29], bytes[30], bytes[31], bytes[32]]);
    let actual_crc = crc32fast::hash(&bytes[12..29]);
    if expected_crc != actual_crc {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Archivo PNG corrupto (CRC IHDR inválido) en {}.", label),
        ));
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    validate_dims(width, height, label)?;
    Ok((width, height))
}

fn parse_jpeg_dims(bytes: &[u8], label: &str) -> Result<(u32, u32), (StatusCode, String)> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Cabecera JPEG inválida en {}.", label),
        ));
    }
    let mut i = 2usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i] != 0xFF {
            i += 1;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x00 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) || marker == 0xD8 {
            continue;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > bytes.len() {
            break;
        }
        let is_sof = matches!(
            marker,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
        );
        if is_sof && seg_len >= 7 {
            let height = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let width = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            validate_dims(width, height, label)?;
            return Ok((width, height));
        }
        i += seg_len;
    }

    Err((
        StatusCode::BAD_REQUEST,
        format!("No se pudieron validar las dimensiones JPEG de {}.", label),
    ))
}

fn parse_webp_dims(bytes: &[u8], label: &str) -> Result<(u32, u32), (StatusCode, String)> {
    if bytes.len() < 20 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Cabecera WebP inválida en {}.", label),
        ));
    }
    let chunk = &bytes[12..16];
    let (width, height) = match chunk {
        b"VP8X" => {
            if bytes.len() < 30 {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("Archivo WebP VP8X truncado en {}.", label),
                ));
            }
            let vp8x_len = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) as usize;
            if vp8x_len < 10 || 20usize.saturating_add(vp8x_len) > bytes.len() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("Sub-chunk VP8X inválido o truncado en {}.", label),
                ));
            }
            let mut offset = 20usize.saturating_add(vp8x_len + (vp8x_len & 1));
            let mut has_bitstream_chunk = false;
            while let Some(hdr) = bytes.get(offset..offset + 8) {
                let tag = &hdr[0..4];
                let chunk_len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
                let data_start = offset + 8;
                let Some(data_end) = data_start.checked_add(chunk_len) else {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        format!("Sub-chunk WebP desbordado en {}.", label),
                    ));
                };
                if data_end > bytes.len() {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        format!("Sub-chunk WebP truncado en {}.", label),
                    ));
                }
                let payload = &bytes[data_start..data_end];
                match tag {
                    b"VP8L" => {
                        if payload.len() < 5 || payload[0] != 0x2F {
                            return Err((
                                StatusCode::BAD_REQUEST,
                                format!("Bitstream VP8L inválido dentro de WebP VP8X en {}.", label),
                            ));
                        }
                        has_bitstream_chunk = true;
                    }
                    b"VP8 " => {
                        if payload.len() < 10
                            || ((payload[0] & 1) == 0
                                && (payload[3] != 0x9D || payload[4] != 0x01 || payload[5] != 0x2A))
                        {
                            return Err((
                                StatusCode::BAD_REQUEST,
                                format!("Bitstream VP8 inválido dentro de WebP VP8X en {}.", label),
                            ));
                        }
                        has_bitstream_chunk = true;
                    }
                    b"ANMF" if payload.len() >= 16 => {
                        has_bitstream_chunk = true;
                    }
                    _ => {}
                }
                let padded_len = chunk_len.checked_add(chunk_len & 1).ok_or_else(|| {
                    (
                        StatusCode::BAD_REQUEST,
                        format!("Tamaño de sub-chunk WebP inválido en {}.", label),
                    )
                })?;
                let next_offset = data_start.checked_add(padded_len).ok_or_else(|| {
                    (
                        StatusCode::BAD_REQUEST,
                        format!("Offset WebP inválido en {}.", label),
                    )
                })?;
                offset = next_offset;
            }
            if !has_bitstream_chunk {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("Archivo WebP VP8X sin bitstream de imagen válido en {}.", label),
                ));
            }
            let w = 1 + (u32::from(bytes[24])
                | (u32::from(bytes[25]) << 8)
                | (u32::from(bytes[26]) << 16));
            let h = 1 + (u32::from(bytes[27])
                | (u32::from(bytes[28]) << 8)
                | (u32::from(bytes[29]) << 16));
            (w, h)
        }
        b"VP8L" => {
            if bytes.len() < 25 || bytes[20] != 0x2F {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("Archivo WebP VP8L inválido en {}.", label),
                ));
            }
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            (w, h)
        }
        b"VP8 " => {
            if bytes.len() < 30
                || bytes[23] != 0x9D
                || bytes[24] != 0x01
                || bytes[25] != 0x2A
            {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("Keyframe WebP VP8 inválido en {}.", label),
                ));
            }
            let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF) as u32;
            let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF) as u32;
            (w, h)
        }
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Formato WebP no reconocido en {}.", label),
            ));
        }
    };

    validate_dims(width, height, label)?;
    Ok((width, height))
}

/// Valida estrictamente la firma mágica binaria y dimensiones de una fotografía comprimida
/// (WebP, JPEG o PNG) sin confiar en la extensión ni cabecera HTTP enviada por el cliente.
pub fn validate_checklist_image(
    bytes: &[u8],
    label: &str,
) -> Result<ValidatedChecklistImage, (StatusCode, String)> {
    if bytes.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("La imagen {} está vacía.", label),
        ));
    }
    if bytes.len() > CHECKLIST_IMAGE_MAX_BYTES {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "La imagen {} excede el límite comprimido permitido de 1.5 MB ({:.2} MB).",
                label,
                bytes.len() as f64 / (1024.0 * 1024.0)
            ),
        ));
    }

    let (mime_type, width, height) = if bytes.len() >= 12
        && &bytes[0..4] == b"RIFF"
        && &bytes[8..12] == b"WEBP"
    {
        let (w, h) = parse_webp_dims(bytes, label)?;
        ("image/webp".to_string(), w, h)
    } else if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let (w, h) = parse_jpeg_dims(bytes, label)?;
        ("image/jpeg".to_string(), w, h)
    } else if bytes.len() >= 8 && bytes[..8] == PNG_SIGNATURE {
        let (w, h) = parse_png_dims(bytes, label)?;
        ("image/png".to_string(), w, h)
    } else {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "Formato no soportado en {}: solo se admiten imágenes reales WebP, JPEG o PNG.",
                label
            ),
        ));
    };

    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let sha256_hex = hex::encode(hasher.finalize());

    Ok(ValidatedChecklistImage {
        mime_type,
        width_px: width as i32,
        height_px: height as i32,
        file_size_bytes: bytes.len() as i32,
        sha256_hex,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::from(PNG_SIGNATURE);
        out.extend_from_slice(&13u32.to_be_bytes());
        let mut ihdr = Vec::from(&b"IHDR"[..]);
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        let crc = crc32fast::hash(&ihdr);
        out.extend_from_slice(&ihdr);
        out.extend_from_slice(&crc.to_be_bytes());
        out
    }

    fn minimal_jpeg(w: u16, h: u16) -> Vec<u8> {
        vec![
            0xFF, 0xD8, // SOI
            0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, // APP0 dummy
            0xFF, 0xC0, 0x00, 0x0B, 8, (h >> 8) as u8, h as u8, (w >> 8) as u8, w as u8, 3,
            0x01, 0x11, 0x00, // SOF0
            0xFF, 0xD9, // EOI
        ]
    }

    fn minimal_webp_vp8x(w: u32, h: u32) -> Vec<u8> {
        let mut out = vec![0u8; 30 + 34];
        out[0..4].copy_from_slice(b"RIFF");
        out[8..12].copy_from_slice(b"WEBP");
        out[12..16].copy_from_slice(b"VP8X");
        out[16..20].copy_from_slice(&10u32.to_le_bytes());
        let wm1 = w - 1;
        let hm1 = h - 1;
        out[24] = wm1 as u8;
        out[25] = (wm1 >> 8) as u8;
        out[26] = (wm1 >> 16) as u8;
        out[27] = hm1 as u8;
        out[28] = (hm1 >> 8) as u8;
        out[29] = (hm1 >> 16) as u8;
        // Sub-chunk VP8L con bitstream real válido
        out[30..34].copy_from_slice(b"VP8L");
        out[34..38].copy_from_slice(&26u32.to_le_bytes());
        out[38] = 0x2F;
        let packed = (w - 1) | ((h - 1) << 14);
        out[39..43].copy_from_slice(&packed.to_le_bytes());
        out
    }

    fn bogus_webp_vp8x_stub(w: u32, h: u32) -> Vec<u8> {
        let mut out = vec![0u8; 30];
        out[0..4].copy_from_slice(b"RIFF");
        out[8..12].copy_from_slice(b"WEBP");
        out[12..16].copy_from_slice(b"VP8X");
        out[16..20].copy_from_slice(&10u32.to_le_bytes());
        let wm1 = w - 1;
        let hm1 = h - 1;
        out[24] = wm1 as u8;
        out[25] = (wm1 >> 8) as u8;
        out[26] = (wm1 >> 16) as u8;
        out[27] = hm1 as u8;
        out[28] = (hm1 >> 8) as u8;
        out[29] = (hm1 >> 16) as u8;
        out
    }

    fn minimal_webp_vp8l(w: u32, h: u32) -> Vec<u8> {
        let mut out = vec![0u8; 25];
        out[0..4].copy_from_slice(b"RIFF");
        out[8..12].copy_from_slice(b"WEBP");
        out[12..16].copy_from_slice(b"VP8L");
        out[20] = 0x2F;
        let packed = (w - 1) | ((h - 1) << 14);
        out[21..25].copy_from_slice(&packed.to_le_bytes());
        out
    }

    #[test]
    fn validates_webp_jpeg_and_png_and_rejects_svg_or_oversized() {
        let webp_x = validate_checklist_image(&minimal_webp_vp8x(1280, 960), "foto_1").unwrap();
        assert_eq!(webp_x.mime_type, "image/webp");
        assert_eq!((webp_x.width_px, webp_x.height_px), (1280, 960));

        // Rechaza stub VP8X truncado o sin sub-chunk bitstream real (VP8/VP8L/ANMF)
        assert!(validate_checklist_image(&bogus_webp_vp8x_stub(1280, 960), "stub_vp8x").is_err());

        let webp_l = validate_checklist_image(&minimal_webp_vp8l(800, 600), "foto_2").unwrap();
        assert_eq!(webp_l.mime_type, "image/webp");
        assert_eq!((webp_l.width_px, webp_l.height_px), (800, 600));

        let jpg = validate_checklist_image(&minimal_jpeg(1024, 768), "foto_3").unwrap();
        assert_eq!(jpg.mime_type, "image/jpeg");
        assert_eq!((jpg.width_px, jpg.height_px), (1024, 768));

        let png = validate_checklist_image(&minimal_png(640, 480), "foto_4").unwrap();
        assert_eq!(png.mime_type, "image/png");
        assert_eq!((png.width_px, png.height_px), (640, 480));

        // SVG XSS o HTML disfrazado es rechazado
        assert!(validate_checklist_image(b"<svg onload=alert(1)></svg>", "svg").is_err());
        assert!(validate_checklist_image(b"", "empty").is_err());
        let too_big = vec![0xFFu8; CHECKLIST_IMAGE_MAX_BYTES + 1];
        assert!(validate_checklist_image(&too_big, "big").is_err());
    }
}
