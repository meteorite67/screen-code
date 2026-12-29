//! Apple's own readers for barcodes and for text, which every Mac has. They are
//! made for camera photos and cope well with blur, curves and glare. Mac only.

use image::GrayImage;
use objc2::{runtime::AnyObject, AnyThread, ClassType};
use objc2_core_foundation::CFData;
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage,
};
use objc2_foundation::{NSArray, NSDictionary};
use objc2_vision::{
    VNBarcodeObservation, VNDetectBarcodesRequest, VNImageOption, VNImageRequestHandler, VNRequest,
};

use super::Point;

/// A code found by Apple's reader. Corners are in pixels of the given picture.
pub struct Found {
    pub text: String,
    pub format: &'static str,
    pub corners: [Point; 4],
}

pub fn read(gray: &GrayImage) -> Vec<Found> {
    objc2::rc::autoreleasepool(|_| try_read(gray)).unwrap_or_default()
}

fn try_read(gray: &GrayImage) -> Option<Vec<Found>> {
    // SAFETY: plain object creation.
    let request = unsafe { VNDetectBarcodesRequest::new() };
    perform(request.as_super().as_super(), gray)?;

    // SAFETY: read after the request has finished, on the same thread.
    let results = unsafe { request.results() }?;
    let (width, height) = (gray.width() as f32, gray.height() as f32);
    Some(results.iter().filter_map(|result| describe(&result, width, height)).collect())
}

fn perform(request: &VNRequest, gray: &GrayImage) -> Option<()> {
    let image = to_cg_image(gray)?;
    // SAFETY: plain object creation with an empty options dictionary.
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            &image,
            &NSDictionary::<VNImageOption, AnyObject>::new(),
        )
    };
    handler.performRequests_error(&NSArray::from_slice(&[request])).ok()
}

/// Reading printed text.
pub mod text {
    use image::GrayImage;
    use objc2::ClassType;
    use objc2_vision::{VNRecognizeTextRequest, VNRequestTextRecognitionLevel};

    use crate::scan::printed::Line;

    pub fn read(gray: &GrayImage) -> Vec<Line> {
        objc2::rc::autoreleasepool(|_| try_read(gray)).unwrap_or_default()
    }

    fn try_read(gray: &GrayImage) -> Option<Vec<Line>> {
        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        // Numbers are not words; "corrections" would only spoil them.
        request.setUsesLanguageCorrection(false);
        super::perform(request.as_super().as_super(), gray)?;

        let results = request.results()?;
        let (width, height) = (gray.width() as f32, gray.height() as f32);
        let lines = results.iter().filter_map(|result| {
            // Upside-down text is read too, but its pieces are in the wrong order.
            let (start, end) = unsafe { (result.topLeft(), result.topRight()) };
            if end.x - start.x < (end.y - start.y).abs() {
                return None;
            }
            // SAFETY: these only read values from a finished result.
            let (choices, place) = unsafe { (result.topCandidates(5), result.boundingBox()) };
            // Fractions of the picture, measured from the bottom left.
            let (left, bottom) = (place.origin.x as f32, 1.0 - place.origin.y as f32);
            Some(Line {
                choices: choices.iter().map(|choice| choice.string().to_string()).collect(),
                left: left * width,
                right: (left + place.size.width as f32) * width,
                top: (bottom - place.size.height as f32) * height,
                bottom: bottom * height,
            })
        });
        Some(lines.collect())
    }
}

fn describe(result: &VNBarcodeObservation, width: f32, height: f32) -> Option<Found> {
    // SAFETY: these only read values from a finished result.
    let (symbology, text, corners) = unsafe {
        (
            result.symbology().to_string(),
            result.payloadStringValue()?.to_string(),
            [result.topLeft(), result.topRight(), result.bottomRight(), result.bottomLeft()],
        )
    };
    Some(Found {
        text,
        format: format_name(&symbology)?,
        // Fractions of the picture, measured from the bottom left.
        corners: corners.map(|p| Point { x: p.x as f32 * width, y: (1.0 - p.y as f32) * height }),
    })
}

/// Our name for a format. Formats we do not offer give nothing, and so does
/// Interleaved 2 of 5 without a check digit, which often "reads" printed text.
fn format_name(symbology: &str) -> Option<&'static str> {
    Some(match symbology.strip_prefix("VNBarcodeSymbology")? {
        "QR" => "QR Code",
        "MicroQR" => "Micro QR Code",
        "Aztec" => "Aztec",
        "DataMatrix" => "Data Matrix",
        "PDF417" => "PDF417",
        "EAN13" => "EAN-13",
        "EAN8" => "EAN-8",
        "UPCE" => "UPC-E",
        "Code128" => "Code 128",
        name if name.starts_with("Code39") => "Code 39",
        name if name.starts_with("Code93") => "Code 93",
        "Codabar" => "Codabar",
        "ITF14" | "I2of5Checksum" => "ITF",
        name if name.starts_with("GS1DataBar") => "DataBar",
        _ => return None,
    })
}

fn to_cg_image(gray: &GrayImage) -> Option<objc2_core_foundation::CFRetained<CGImage>> {
    let data = CFData::from_bytes(gray.as_raw());
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    let space = CGColorSpace::new_device_gray()?;
    let (width, height) = (gray.width() as usize, gray.height() as usize);
    // SAFETY: the data holds exactly one byte per pixel, `width` per row.
    unsafe {
        CGImage::new(
            width,
            height,
            8,
            8,
            width,
            Some(&space),
            CGBitmapInfo(0),
            Some(&provider),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}
