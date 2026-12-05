//! Pipeline de imagen: decodificar, orientar, normalizar, redimensionar y codificar WebP.
//!
//! Contrato: `docs/SKILL.md` §3. El orden no es negociable: **orientación EXIF antes de
//! descartar metadatos**, porque después ya no hay de dónde sacarla. El decodificado a píxeles y
//! la recodificación descartan EXIF, GPS, XMP, ICC y comentarios.

use std::borrow::Cow;
use std::io::Cursor;

use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageReader, Rgb, RgbImage};
use zeroize::Zeroizing;

use super::{
    CLINICAL_MAX_SIDE, CLINICAL_QUALITY, MAX_INPUT_BYTES, MAX_PIXELS, MediaError,
    THUMBNAIL_MAX_SIDE, THUMBNAIL_QUALITY, sha256_hex,
};

/// Resultado del pipeline, antes de cifrar.
///
/// Los buffers WebP van en `Zeroizing` porque contienen la imagen clínica en claro. No se deriva
/// `Debug`: imprimiría esos bytes.
pub struct PreparedMedia {
    /// SHA-256 del WebP clínico. Es el nombre y el AAD de los dos blobs.
    pub hash: String,
    /// WebP clínico, lado mayor ≤ 2048, calidad 88.
    pub clinical: Zeroizing<Vec<u8>>,
    /// WebP miniatura, lado mayor ≤ 320, calidad 70.
    pub thumbnail: Zeroizing<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub thumbnail_width: u32,
    pub thumbnail_height: u32,
}

/// Transforma bytes de imagen en los dos WebP y su hash.
pub fn prepare_media(input: &[u8]) -> Result<PreparedMedia, MediaError> {
    check_input_len(input.len())?;

    let reader = ImageReader::new(Cursor::new(input))
        .with_guessed_format()
        .map_err(MediaError::ImageIo)?;
    let mut decoder = reader.into_decoder()?;

    let (width, height) = decoder.dimensions();
    check_dimensions(width, height)?;

    // La orientación se lee antes de descartar el EXIF. Si el EXIF está malformado, el decoder
    // devuelve error; no se adivina una orientación.
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);

    let rgb = to_rgb_over_white(&image);

    let (clinical_width, clinical_height) =
        fit_within(rgb.width(), rgb.height(), CLINICAL_MAX_SIDE);
    let (thumb_width, thumb_height) = fit_within(rgb.width(), rgb.height(), THUMBNAIL_MAX_SIDE);

    let clinical_rgb =
        resized_if_needed(&rgb, clinical_width, clinical_height, FilterType::Lanczos3);
    let thumbnail_rgb = resized_if_needed(&rgb, thumb_width, thumb_height, FilterType::Triangle);

    let clinical = encode_webp(&clinical_rgb, CLINICAL_QUALITY)?;
    let thumbnail = encode_webp(&thumbnail_rgb, THUMBNAIL_QUALITY)?;
    let hash = sha256_hex(&clinical);

    Ok(PreparedMedia {
        hash,
        clinical,
        thumbnail,
        width: clinical_width,
        height: clinical_height,
        thumbnail_width: thumb_width,
        thumbnail_height: thumb_height,
    })
}

fn check_input_len(len: usize) -> Result<(), MediaError> {
    if len > MAX_INPUT_BYTES {
        Err(MediaError::TooLarge {
            bytes: len,
            max: MAX_INPUT_BYTES,
        })
    } else {
        Ok(())
    }
}

fn check_dimensions(width: u32, height: u32) -> Result<(), MediaError> {
    if width == 0 || height == 0 {
        return Err(MediaError::ZeroDimensions);
    }

    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        Err(MediaError::TooManyPixels {
            pixels,
            max: MAX_PIXELS,
        })
    } else {
        Ok(())
    }
}

/// Convierte a RGB8 componiendo el alfa sobre blanco. Un PNG transparente no deja halos negros
/// ni colores premultiplicados.
fn to_rgb_over_white(image: &DynamicImage) -> RgbImage {
    let rgba = image.to_rgba8();
    let mut rgb = RgbImage::new(rgba.width(), rgba.height());

    for (x, y, pixel) in rgba.enumerate_pixels() {
        let alpha = u32::from(pixel[3]);
        let blend = |channel: u8| -> u8 {
            let channel = u32::from(channel);
            ((channel * alpha + 255 * (255 - alpha) + 127) / 255) as u8
        };
        rgb.put_pixel(
            x,
            y,
            Rgb([blend(pixel[0]), blend(pixel[1]), blend(pixel[2])]),
        );
    }

    rgb
}

/// Lado mayor ≤ `max`, sin ampliar nunca.
fn fit_within(width: u32, height: u32, max: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= max {
        return (width, height);
    }

    let scale = f64::from(max) / f64::from(longest);
    let scaled_width = ((f64::from(width) * scale).round() as u32).max(1);
    let scaled_height = ((f64::from(height) * scale).round() as u32).max(1);
    (scaled_width, scaled_height)
}

fn resized_if_needed<'a>(
    image: &'a RgbImage,
    width: u32,
    height: u32,
    filter: FilterType,
) -> Cow<'a, RgbImage> {
    if image.dimensions() == (width, height) {
        Cow::Borrowed(image)
    } else {
        Cow::Owned(image::imageops::resize(image, width, height, filter))
    }
}

fn encode_webp(image: &RgbImage, quality: f32) -> Result<Zeroizing<Vec<u8>>, MediaError> {
    let encoder = webp::Encoder::from_rgb(image.as_raw(), image.width(), image.height());
    let encoded = encoder
        .encode_simple(false, quality)
        .map_err(|err| MediaError::Encode(format!("{err:?}")))?;
    Ok(Zeroizing::new(encoded.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ExtendedColorType, ImageEncoder, ImageFormat, Rgba, RgbaImage};

    fn encode_png_rgb(image: &RgbImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(image.clone())
            .write_to(&mut out, ImageFormat::Png)
            .expect("PNG");
        out.into_inner()
    }

    fn encode_png_rgba(image: &RgbaImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image.clone())
            .write_to(&mut out, ImageFormat::Png)
            .expect("PNG");
        out.into_inner()
    }

    fn encode_jpeg(image: &RgbImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95);
        encoder
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                ExtendedColorType::Rgb8,
            )
            .expect("JPEG");
        out.into_inner()
    }

    fn decode_webp(bytes: &[u8]) -> RgbImage {
        image::load_from_memory_with_format(bytes, ImageFormat::WebP)
            .expect("WebP")
            .to_rgb8()
    }

    fn quadrants_image() -> RgbImage {
        let mut image = RgbImage::new(32, 16);
        for y in 0..16 {
            for x in 0..32 {
                let color = match (x < 16, y < 8) {
                    (true, true) => Rgb([255, 0, 0]),       // TL rojo
                    (false, true) => Rgb([0, 255, 0]),      // TR verde
                    (true, false) => Rgb([0, 0, 255]),      // BL azul
                    (false, false) => Rgb([255, 255, 255]), // BR blanco
                };
                image.put_pixel(x, y, color);
            }
        }
        image
    }

    /// Inserta un APP1 EXIF mínimo con solo el tag Orientation (0x0112).
    fn jpeg_with_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II");
        tiff.extend_from_slice(&42u16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes());
        tiff.extend_from_slice(&1u16.to_le_bytes()); // cantidad de entradas
        tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation
        tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        tiff.extend_from_slice(&1u32.to_le_bytes()); // count
        tiff.extend_from_slice(&orientation.to_le_bytes());
        tiff.extend_from_slice(&[0, 0]);
        tiff.extend_from_slice(&0u32.to_le_bytes()); // siguiente IFD

        let mut app1 = Vec::new();
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(&tiff);

        let length = (app1.len() + 2) as u16;
        let mut out = Vec::with_capacity(jpeg.len() + 4 + app1.len());
        out.extend_from_slice(&jpeg[0..2]); // SOI
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&length.to_be_bytes());
        out.extend_from_slice(&app1);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    fn sample_quadrants(image: &RgbImage) -> [Rgb<u8>; 4] {
        let width = image.width();
        let height = image.height();
        [
            *image.get_pixel(width / 4, height / 4),
            *image.get_pixel(3 * width / 4, height / 4),
            *image.get_pixel(width / 4, 3 * height / 4),
            *image.get_pixel(3 * width / 4, 3 * height / 4),
        ]
    }

    fn nearest_label(color: Rgb<u8>) -> char {
        let references = [
            ('R', [255u8, 0, 0]),
            ('G', [0, 255, 0]),
            ('B', [0, 0, 255]),
            ('W', [255, 255, 255]),
        ];
        references
            .iter()
            .min_by_key(|(_, reference)| {
                let distance: i32 = (0..3)
                    .map(|i| {
                        let diff = i32::from(color[i]) - i32::from(reference[i]);
                        diff * diff
                    })
                    .sum();
                distance
            })
            .map(|(label, _)| *label)
            .expect("hay referencias")
    }

    fn quadrant_labels(image: &RgbImage) -> [char; 4] {
        let colors = sample_quadrants(image);
        [
            nearest_label(colors[0]),
            nearest_label(colors[1]),
            nearest_label(colors[2]),
            nearest_label(colors[3]),
        ]
    }

    #[test]
    fn aplica_las_ocho_orientaciones_exif() {
        // TESTING 3.1. La imagen base tiene cuatro cuadrantes distinguibles.
        let base_jpeg = encode_jpeg(&quadrants_image());
        let expected = [
            (1u16, ['R', 'G', 'B', 'W'], (32, 16)),
            (2, ['G', 'R', 'W', 'B'], (32, 16)),
            (3, ['W', 'B', 'G', 'R'], (32, 16)),
            (4, ['B', 'W', 'R', 'G'], (32, 16)),
            (5, ['R', 'B', 'G', 'W'], (16, 32)),
            (6, ['B', 'R', 'W', 'G'], (16, 32)),
            (7, ['W', 'G', 'B', 'R'], (16, 32)),
            (8, ['G', 'W', 'R', 'B'], (16, 32)),
        ];

        for (orientation, labels, dimensions) in expected {
            let jpeg = jpeg_with_orientation(&base_jpeg, orientation);
            let prepared = prepare_media(&jpeg).expect("prepara");
            let decoded = decode_webp(&prepared.clinical);

            assert_eq!(
                decoded.dimensions(),
                dimensions,
                "dimensiones de la orientación {orientation}"
            );
            assert_eq!(
                quadrant_labels(&decoded),
                labels,
                "cuadrantes de la orientación {orientation}"
            );
        }
    }

    #[test]
    fn descarta_metadatos_y_no_copia_exif() {
        // TESTING 3.2.
        let jpeg = jpeg_with_orientation(&encode_jpeg(&quadrants_image()), 6);
        assert!(jpeg.windows(4).any(|window| window == b"Exif"));

        let prepared = prepare_media(&jpeg).expect("prepara");
        for marker in [b"Exif".as_slice(), b"EXIF", b"ICCP", b"XMP "] {
            assert!(
                !prepared
                    .clinical
                    .windows(marker.len())
                    .any(|window| window == marker),
                "el WebP no debe contener {marker:?}"
            );
        }
    }

    #[test]
    fn compone_alfa_sobre_blanco() {
        // TESTING 3.3.
        let mut image = RgbaImage::new(4, 4);
        for y in 0..4 {
            for x in 0..4 {
                let pixel = match (x < 2, y < 2) {
                    (true, true) => Rgba([0, 0, 0, 0]),      // transparente
                    (false, true) => Rgba([255, 0, 0, 255]), // rojo opaco
                    (true, false) => Rgba([255, 0, 0, 128]), // rojo al 50%
                    (false, false) => Rgba([255, 255, 255, 255]),
                };
                image.put_pixel(x, y, pixel);
            }
        }

        let prepared = prepare_media(&encode_png_rgba(&image)).expect("prepara");
        let decoded = decode_webp(&prepared.clinical);

        let transparente = decoded.get_pixel(0, 0);
        assert!(transparente[0] >= 250 && transparente[1] >= 250 && transparente[2] >= 250);

        let opaco = decoded.get_pixel(3, 0);
        assert!(opaco[0] >= 245 && opaco[1] <= 10 && opaco[2] <= 10);

        let medio = decoded.get_pixel(0, 3);
        assert!(
            (medio[0] as i16 - 255).abs() <= 10
                && (medio[1] as i16 - 127).abs() <= 10
                && (medio[2] as i16 - 127).abs() <= 10
        );
    }

    #[test]
    fn reduce_sin_ampliar_y_respeta_el_lado_mayor() {
        // TESTING 3.5.
        let grande = RgbImage::from_pixel(4000, 2000, Rgb([10, 20, 30]));
        let prepared = prepare_media(&encode_png_rgb(&grande)).expect("prepara grande");
        assert_eq!((prepared.width, prepared.height), (2048, 1024));
        assert_eq!(
            (prepared.thumbnail_width, prepared.thumbnail_height),
            (320, 160)
        );
        assert_eq!(decode_webp(&prepared.clinical).dimensions(), (2048, 1024));
        assert_eq!(decode_webp(&prepared.thumbnail).dimensions(), (320, 160));

        let chico = RgbImage::from_pixel(100, 50, Rgb([1, 2, 3]));
        let prepared = prepare_media(&encode_png_rgb(&chico)).expect("prepara chico");
        assert_eq!((prepared.width, prepared.height), (100, 50));
        assert_eq!(
            (prepared.thumbnail_width, prepared.thumbnail_height),
            (100, 50)
        );
    }

    #[test]
    fn rechaza_entradas_fuera_de_limite() {
        // TESTING 3.4.
        assert!(matches!(
            check_input_len(MAX_INPUT_BYTES + 1),
            Err(MediaError::TooLarge { .. })
        ));
        assert!(matches!(
            check_dimensions(10_000, 5_001),
            Err(MediaError::TooManyPixels { .. })
        ));
        assert!(matches!(
            check_dimensions(0, 10),
            Err(MediaError::ZeroDimensions)
        ));

        let enorme = vec![0u8; MAX_INPUT_BYTES + 1];
        assert!(matches!(
            prepare_media(&enorme),
            Err(MediaError::TooLarge { .. })
        ));
    }

    #[test]
    fn acepta_los_formatos_soportados() {
        // TESTING 3.10: las features de `image` están habilitadas de verdad.
        let image = RgbImage::from_pixel(8, 8, Rgb([10, 20, 30]));
        for format in [ImageFormat::Bmp, ImageFormat::Gif, ImageFormat::Tiff] {
            let mut out = Cursor::new(Vec::new());
            DynamicImage::ImageRgb8(image.clone())
                .write_to(&mut out, format)
                .expect("codifica");
            let prepared = prepare_media(out.get_ref()).expect("prepara");
            assert_eq!(prepared.width, 8, "formato {format:?}");
        }
    }

    #[test]
    fn un_archivo_que_no_es_imagen_falla() {
        assert!(matches!(
            prepare_media(b"esto no es una imagen"),
            Err(MediaError::Decode(_))
        ));
    }
}
