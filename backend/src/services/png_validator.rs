use axum::http::StatusCode;
use sha2::{Digest, Sha256};

pub const BRAND_LOGO_MAX_BYTES: usize = 2 * 1024 * 1024; // 2 MiB exactos
pub const BRAND_LOGO_REQUIRED_DIM: u32 = 512;
pub const BRAND_LOGO_PWA_192_DIM: u32 = 192;

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

#[derive(Debug, Clone)]
pub struct ValidatedPngInfo {
    pub width: u32,
    pub height: u32,
    pub sha256_hex: String,
    pub size_bytes: usize,
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// Valida estrictamente la estructura binaria PNG (firma mágica, CRC de IHDR,
/// tipo de color/profundidad, presencia de IDAT y fin exacto en IEND) y exige dimensiones exactas.
pub fn validate_png_dimensions(
    bytes: &[u8],
    expected_width: u32,
    expected_height: u32,
    label: &str,
) -> Result<ValidatedPngInfo, (StatusCode, String)> {
    if bytes.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("El archivo de {} está vacío.", label),
        ));
    }
    if bytes.len() > BRAND_LOGO_MAX_BYTES {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "El archivo de {} supera el máximo permitido de 2 MB ({:.2} MB).",
                label,
                bytes.len() as f64 / (1024.0 * 1024.0)
            ),
        ));
    }
    if bytes.len() < 33 || bytes[..8] != PNG_SIGNATURE {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "Formato inválido en {}: solo se permiten imágenes PNG válidas (.png).",
                label
            ),
        ));
    }

    let ihdr_len = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let ihdr_type = &bytes[12..16];
    if ihdr_len != 13 || ihdr_type != b"IHDR" {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Cabecera PNG (IHDR) inválida en {}.", label),
        ));
    }
    let ihdr_end = 16 + 13;
    let expected_crc = u32::from_be_bytes([
        bytes[ihdr_end],
        bytes[ihdr_end + 1],
        bytes[ihdr_end + 2],
        bytes[ihdr_end + 3],
    ]);
    let actual_crc = crc32_ieee(&bytes[12..ihdr_end]);
    if expected_crc != actual_crc {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("El archivo PNG {} tiene cabecera corrupta (CRC inválido).", label),
        ));
    }

    let ihdr = &bytes[16..ihdr_end];
    let width = u32::from_be_bytes([ihdr[0], ihdr[1], ihdr[2], ihdr[3]]);
    let height = u32::from_be_bytes([ihdr[4], ihdr[5], ihdr[6], ihdr[7]]);
    let bit_depth = ihdr[8];
    let color_type = ihdr[9];
    let compression = ihdr[10];
    let filter_method = ihdr[11];
    let interlace = ihdr[12];

    let valid_bit_depth = matches!(bit_depth, 1 | 2 | 4 | 8 | 16);
    let valid_color_type = matches!(color_type, 0 | 2 | 3 | 4 | 6);
    if !valid_bit_depth
        || !valid_color_type
        || compression != 0
        || filter_method != 0
        || interlace > 1
    {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Parámetros de color o compresión PNG no soportados en {}.", label),
        ));
    }

    // Recorrer chunks hasta IEND verificando integridad estructural y ausencia de cola truncada
    let mut offset = ihdr_end + 4;
    let mut has_idat = false;
    let mut has_iend = false;

    while offset < bytes.len() {
        if bytes.len() - offset < 12 {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Estructura PNG truncada en {}.", label),
            ));
        }
        let chunk_len = u32::from_be_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]) as usize;
        let chunk_type = &bytes[offset + 4..offset + 8];
        let Some(data_start) = offset.checked_add(8) else {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Chunk PNG fuera de rango en {}.", label),
            ));
        };
        let Some(crc_start) = data_start.checked_add(chunk_len) else {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Chunk PNG fuera de rango en {}.", label),
            ));
        };
        let Some(next_offset) = crc_start.checked_add(4) else {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Chunk PNG fuera de rango en {}.", label),
            ));
        };
        if next_offset > bytes.len() {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Archivo PNG incompleto o corrupto en {}.", label),
            ));
        }
        let chunk_crc = u32::from_be_bytes([
            bytes[crc_start],
            bytes[crc_start + 1],
            bytes[crc_start + 2],
            bytes[crc_start + 3],
        ]);
        if crc32_ieee(&bytes[offset + 4..crc_start]) != chunk_crc {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Chunk PNG dañado (CRC inválido) en {}.", label),
            ));
        }
        if chunk_type == b"IDAT" && chunk_len > 0 {
            has_idat = true;
        }
        offset = next_offset;
        if chunk_type == b"IEND" {
            has_iend = true;
            if chunk_len != 0 || offset != bytes.len() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("El archivo PNG {} contiene datos adicionales tras IEND.", label),
                ));
            }
            break;
        }
    }

    if !has_idat || !has_iend {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("El archivo {} no es un PNG completo válido (falta IDAT o IEND).", label),
        ));
    }

    if width != expected_width || height != expected_height {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "Dimensión inválida en {}: se requiere exactamente {} × {} px (tu imagen mide {} × {} px).",
                label, expected_width, expected_height, width, height
            ),
        ));
    }

    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let sha256_hex = hex::encode(hasher.finalize());

    Ok(ValidatedPngInfo {
        width,
        height,
        sha256_hex,
        size_bytes: bytes.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_minimal_png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::from(PNG_SIGNATURE);

        let mut ihdr = Vec::with_capacity(17);
        ihdr.extend_from_slice(b"IHDR");
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        let ihdr_crc = crc32_ieee(&ihdr);
        out.extend_from_slice(&(13u32).to_be_bytes());
        out.extend_from_slice(&ihdr);
        out.extend_from_slice(&ihdr_crc.to_be_bytes());

        let mut idat = Vec::new();
        idat.extend_from_slice(b"IDAT");
        idat.extend_from_slice(&[0x78, 0x9c, 0x63, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01]);
        let idat_crc = crc32_ieee(&idat);
        out.extend_from_slice(&((idat.len() - 4) as u32).to_be_bytes());
        out.extend_from_slice(&idat);
        out.extend_from_slice(&idat_crc.to_be_bytes());

        let iend = b"IEND";
        let iend_crc = crc32_ieee(iend);
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(iend);
        out.extend_from_slice(&iend_crc.to_be_bytes());
        out
    }

    #[test]
    fn accepts_valid_512x512_png_and_builtin_assets() {
        let valid = build_minimal_png(512, 512);
        let parsed = validate_png_dimensions(&valid, 512, 512, "logo principal")
            .expect("valid 512x512 png must succeed");
        assert_eq!(parsed.width, 512);
        assert_eq!(parsed.height, 512);
        assert_eq!(parsed.sha256_hex.len(), 64);

        let builtin_512 = include_bytes!("../../assets/ordexa-icon-512.png");
        validate_png_dimensions(builtin_512, 512, 512, "ordexa-icon-512")
            .expect("embedded 512 asset must pass strict validation");
        let builtin_192 = include_bytes!("../../assets/ordexa-icon-192.png");
        validate_png_dimensions(builtin_192, 192, 192, "ordexa-icon-192")
            .expect("embedded 192 asset must pass strict validation");
        let builtin_mask = include_bytes!("../../assets/ordexa-icon-maskable-512.png");
        validate_png_dimensions(builtin_mask, 512, 512, "ordexa-icon-maskable-512")
            .expect("embedded maskable asset must pass strict validation");
    }

    #[test]
    fn rejects_wrong_dimensions_svg_and_corrupted_crc() {
        let wrong_dim = build_minimal_png(256, 256);
        let err_dim = validate_png_dimensions(&wrong_dim, 512, 512, "logo")
            .expect_err("256x256 must be rejected");
        assert_eq!(err_dim.0, StatusCode::BAD_REQUEST);
        assert!(err_dim.1.contains("512 × 512"));

        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>";
        let err_svg = validate_png_dimensions(svg, 512, 512, "logo")
            .expect_err("svg must be rejected");
        assert_eq!(err_svg.0, StatusCode::BAD_REQUEST);

        let mut bad_crc = build_minimal_png(512, 512);
        bad_crc[30] ^= 0xFF;
        let err_crc = validate_png_dimensions(&bad_crc, 512, 512, "logo")
            .expect_err("bad crc must be rejected");
        assert_eq!(err_crc.0, StatusCode::BAD_REQUEST);
    }
}
