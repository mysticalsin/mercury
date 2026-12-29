//! Reads the words in pictures and on scanned PDF pages with Apple's text recognition. It all
//! happens on this Mac.

use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::msg_send;
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSSize, NSString};

use crate::{Error, Result};

#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {}
#[link(name = "PDFKit", kind = "framework")]
unsafe extern "C" {}

/// The most pages of one PDF that are looked at.
const MOST_PAGES: usize = 30;

fn failed(why: &str) -> Error {
    Error::Failed(why.to_string())
}

fn found(name: &std::ffi::CStr) -> Result<&'static AnyClass> {
    AnyClass::get(name).ok_or_else(|| failed("Text recognition is not available on this Mac."))
}

/// The two levels of `VNRequestTextRecognitionLevel`.
const ACCURATE: isize = 0;
const FAST: isize = 1;

/// macOS builds its accurate model when a program first reads a picture, and clears it away again
/// while the disk is nearly full. The fast level works without one, so after a failure the rest of a
/// document is read with that.
fn picture(data: &NSData, level: &mut isize) -> Result<String> {
    let read = read_at(data, *level);
    if read.is_ok() || *level == FAST {
        return read;
    }
    *level = FAST;
    read_at(data, FAST)
}

fn read_at(data: &NSData, level: isize) -> Result<String> {
    let requests_class = found(c"VNRecognizeTextRequest")?;
    let handler_class = found(c"VNImageRequestHandler")?;
    // SAFETY: the selectors, argument types and ownership are those Vision documents.
    unsafe {
        let request: Retained<AnyObject> = msg_send![requests_class, new];
        // The person's languages are found on the way.
        let _: () = msg_send![&request, setRecognitionLevel: level];
        let _: () = msg_send![&request, setUsesLanguageCorrection: Bool::YES];
        let _: () = msg_send![&request, setAutomaticallyDetectsLanguage: Bool::YES];
        let handler: Allocated<AnyObject> = msg_send![handler_class, alloc];
        let options = NSDictionary::<NSString, AnyObject>::new();
        let handler: Retained<AnyObject> = msg_send![handler, initWithData: data, options: &*options];
        let requests = NSArray::from_retained_slice(std::slice::from_ref(&request));
        let done: std::result::Result<(), Retained<NSError>> = msg_send![&handler, performRequests: &*requests, error: _];
        done.map_err(|error| Error::Failed(error.localizedDescription().to_string()))?;
        let results: Option<Retained<NSArray<AnyObject>>> = msg_send![&request, results];
        let mut lines = Vec::new();
        for line in results.iter().flat_map(|results| results.iter()) {
            let best: Retained<NSArray<AnyObject>> = msg_send![&line, topCandidates: 1usize];
            if let Some(best) = best.firstObject() {
                let text: Retained<NSString> = msg_send![&best, string];
                lines.push(text.to_string());
            }
        }
        Ok(lines.join("\n"))
    }
}

/// The words in a picture, or an empty text when it has none.
pub fn read_words(image: &[u8]) -> Result<String> {
    autoreleasepool(|_| picture(&NSData::with_bytes(image), &mut ACCURATE.clone()))
}

/// The words on the pages of a PDF, seen as pictures.
pub fn read_pages(pdf: &[u8]) -> Result<String> {
    let class = found(c"PDFDocument")?;
    autoreleasepool(|_| {
        // SAFETY: the selectors, argument types and ownership are those PDFKit documents.
        let document: Option<Retained<AnyObject>> = unsafe {
            let document: Allocated<AnyObject> = msg_send![class, alloc];
            msg_send![document, initWithData: &*NSData::with_bytes(pdf)]
        };
        let document = document.ok_or_else(|| failed("This PDF cannot be opened."))?;
        // SAFETY: as above.
        let pages: usize = unsafe { msg_send![&document, pageCount] };
        let (mut words, mut level) = (Vec::new(), ACCURATE);
        for index in 0..pages.min(MOST_PAGES) {
            let read = autoreleasepool(|_| {
                // SAFETY: the index is below the page count. A thumbnail keeps the page's shape inside
                // the size that is asked for.
                let tiff: Option<Retained<NSData>> = unsafe {
                    let page: Retained<AnyObject> = msg_send![&document, pageAtIndex: index];
                    let size = NSSize::new(1800.0, 1800.0);
                    let image: Retained<AnyObject> = msg_send![&page, thumbnailOfSize: size, forBox: 0isize];
                    msg_send![&image, TIFFRepresentation]
                };
                tiff.map(|tiff| picture(&tiff, &mut level)).transpose()
            })?;
            words.extend(read.filter(|text| !text.is_empty()));
        }
        Ok(words.join("\n"))
    })
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::{NSBitmapImageRep, NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSImage, NSRectFill, NSStringDrawing};
    use objc2_foundation::{NSPoint, NSRect};

    use super::*;

    /// A white picture with one word on it, as TIFF bytes.
    #[allow(deprecated)]
    fn drawn(word: &str) -> (Retained<NSImage>, Retained<NSData>) {
        let size = NSSize::new(900.0, 260.0);
        // SAFETY: drawing into an image of our own, between a lock and its unlock.
        unsafe {
            let image = NSImage::initWithSize(objc2::AnyThread::alloc(), size);
            image.lockFocus();
            NSColor::whiteColor().setFill();
            NSRectFill(NSRect::new(NSPoint::new(0.0, 0.0), size));
            let font = NSFont::systemFontOfSize(96.0);
            let black = NSColor::blackColor();
            let keys = [NSFontAttributeName, NSForegroundColorAttributeName];
            let values: [&AnyObject; 2] = [font.as_ref(), black.as_ref()];
            let attributes = NSDictionary::from_slices(&keys, &values);
            NSString::from_str(word).drawAtPoint_withAttributes(NSPoint::new(60.0, 70.0), Some(&attributes));
            image.unlockFocus();
            let tiff = image.TIFFRepresentation().unwrap();
            let _ = NSBitmapImageRep::imageRepWithData(&tiff).unwrap();
            (image, tiff)
        }
    }

    #[test]
    fn french_is_read_with_its_accents() {
        let (_, tiff) = drawn("Reçu à côté");
        let words = read_words(&tiff.to_vec()).unwrap().to_lowercase();
        assert!(words.contains("reçu") && words.contains("côté"), "{words}");
    }

    #[test]
    fn a_word_is_read_from_a_picture_and_from_a_scanned_page() {
        let (image, tiff) = drawn("HARBOUR LIGHT");
        assert!(read_words(&tiff.to_vec()).unwrap().to_uppercase().contains("HARBOUR"));
        // A page that is nothing but the picture, as a scanner makes it.
        // SAFETY: the selectors, argument types and ownership are those PDFKit documents.
        let pdf: Retained<NSData> = unsafe {
            let page: Allocated<AnyObject> = msg_send![found(c"PDFPage").unwrap(), alloc];
            let page: Retained<AnyObject> = msg_send![page, initWithImage: &*image];
            let document: Retained<AnyObject> = msg_send![found(c"PDFDocument").unwrap(), new];
            let _: () = msg_send![&document, insertPage: &*page, atIndex: 0usize];
            msg_send![&document, dataRepresentation]
        };
        assert!(read_pages(&pdf.to_vec()).unwrap().to_uppercase().contains("LIGHT"));
        assert!(read_words(b"not a picture").is_err());
    }

    /// Without a model that macOS builds first, as on a Mac whose disk is nearly full.
    #[test]
    fn the_fast_level_reads_print_too() {
        let (_, tiff) = drawn("HARBOUR LIGHT");
        assert!(read_at(&tiff, FAST).unwrap().to_uppercase().contains("HARBOUR"));
    }
}
