//! PDF-Anzeige mit Apples `PDFView` direkt im Fenster.

use std::cell::RefCell;
use std::path::Path;

use eframe::egui::{Context, LayerId, Order, Rect};
use objc2::rc::Retained;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSColor, NSPrintInfo, NSView, NSWindowOrderingMode};
use objc2_core_graphics::CGMutablePath;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL};
use objc2_pdf_kit::{PDFDocument, PDFPrintScalingMode, PDFSelection, PDFView};
use objc2_quartz_core::{CAShapeLayer, kCAFillRuleEvenOdd};

use crate::mac;

#[derive(Default)]
struct Holes(RefCell<Vec<NSRect>>);

define_class!(
    /// PDF-Ansicht, die Menüs der App durchscheinen und anklicken lässt.
    // SAFETY: PDFView erlaubt Unterklassen; es gibt kein `Drop`.
    #[unsafe(super(PDFView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Holes]
    #[name = "PapierfensterPdf"]
    struct PdfView;

    impl PdfView {
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            // SAFETY: Haupt-Thread; die Elternansicht lebt, solange diese Ansicht darin liegt.
            let parent = unsafe { self.superview() };
            let local = self.convertPoint_fromView(point, parent.as_deref());
            let inside = |r: &NSRect| {
                local.x >= r.origin.x
                    && local.x < r.origin.x + r.size.width
                    && local.y >= r.origin.y
                    && local.y < r.origin.y + r.size.height
            };
            if self.ivars().0.borrow().iter().any(inside) {
                return std::ptr::null_mut();
            }
            // SAFETY: Aufruf der geerbten Methode mit unveränderten Werten.
            unsafe { msg_send![super(self), hitTest: point] }
        }
    }
);

pub struct Pdf {
    view: Retained<PdfView>,
    document: Retained<PDFDocument>,
    found: Vec<Retained<PDFSelection>>,
    at: usize,
}

impl Pdf {
    /// `None`, wenn die Datei kein PDF ist.
    pub fn open(path: &Path) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let parent = mac::content_view()?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
        // SAFETY: Haupt-Thread; alle Objekte sind gültig.
        unsafe {
            let document = PDFDocument::initWithURL(PDFDocument::alloc(), &url)?;
            let view = PdfView::alloc(mtm).set_ivars(Holes::default());
            let view: Retained<PdfView> = msg_send![super(view), initWithFrame: NSRect::ZERO];
            view.setWantsLayer(true);
            view.setHidden(true);
            view.setAutoScales(true);
            view.setDocument(Some(&document));
            parent.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Above, None);
            Some(Self { view, document, found: Vec::new(), at: 0 })
        }
    }

    /// Mit Passwort geschützt und noch nicht entsperrt.
    pub fn is_locked(&self) -> bool {
        // SAFETY: Haupt-Thread, das Dokument lebt.
        unsafe { self.document.isLocked() }
    }

    pub fn unlock(&self, password: &str) -> bool {
        // SAFETY: wie oben.
        unsafe {
            let ok = self.document.unlockWithPassword(&NSString::from_str(password));
            self.view.setDocument(Some(&self.document));
            ok
        }
    }

    /// Legt die Ansicht an ihre Stelle und spart Menüs aus, die darüber liegen.
    pub fn place(&self, ctx: &Context, rect: Rect, dark: bool) {
        let zoom = f64::from(ctx.zoom_factor());
        let scaled = |r: Rect| {
            NSRect::new(
                NSPoint::new(f64::from(r.left()) * zoom, f64::from(r.top()) * zoom),
                NSSize::new(f64::from(r.width()) * zoom, f64::from(r.height()) * zoom),
            )
        };
        let frame = scaled(rect);
        if self.view.frame() != frame {
            self.view.setFrame(frame);
        }
        let shade = if dark { 0.13 } else { 0.9 };
        // SAFETY: Haupt-Thread.
        unsafe { self.view.setBackgroundColor(&NSColor::colorWithWhite_alpha(shade, 1.0)) };
        let height = frame.size.height;
        let flipped = self.view.isFlipped();
        let holes: Vec<NSRect> = covers(ctx)
            .into_iter()
            .map(|r| r.intersect(rect))
            .filter(Rect::is_positive)
            .map(|r| {
                let mut r = scaled(r.translate(-rect.min.to_vec2()));
                if !flipped {
                    r.origin.y = height - r.origin.y - r.size.height;
                }
                r
            })
            .collect();
        if *self.view.ivars().0.borrow() != holes {
            self.cut(&holes, frame.size);
            *self.view.ivars().0.borrow_mut() = holes;
        }
        if self.view.isHidden() {
            self.view.setHidden(false);
        }
    }

    fn cut(&self, holes: &[NSRect], size: NSSize) {
        let Some(layer) = self.view.layer() else { return };
        // SAFETY: Haupt-Thread; die Ebene übernimmt den Pfad.
        unsafe {
            if holes.is_empty() {
                layer.setMask(None);
                return;
            }
            let path = CGMutablePath::new();
            CGMutablePath::add_rect(Some(&path), std::ptr::null(), NSRect::new(NSPoint::ZERO, size));
            for hole in holes {
                CGMutablePath::add_rect(Some(&path), std::ptr::null(), *hole);
            }
            let mask = CAShapeLayer::new();
            mask.setFillRule(kCAFillRuleEvenOdd);
            mask.setPath(Some(&path));
            layer.setMask(Some(&mask));
        }
    }

    pub fn hide(&self) {
        if !self.view.isHidden() {
            self.view.setHidden(true);
        }
    }

    pub fn pages(&self) -> usize {
        // SAFETY: Haupt-Thread, das Dokument lebt.
        unsafe { self.document.pageCount() }
    }

    /// Aktuelle Seite, ab 1.
    pub fn page(&self) -> usize {
        // SAFETY: wie oben.
        unsafe { self.view.currentPage().map_or(1, |p| self.document.indexForPage(&p) + 1) }
    }

    pub fn go_to(&self, page: usize) {
        // SAFETY: wie oben; die Nummer ist geprüft.
        unsafe {
            if (1..=self.pages()).contains(&page)
                && let Some(page) = self.document.pageAtIndex(page - 1)
            {
                self.view.goToPage(&page);
            }
        }
    }

    pub fn zoom(&self, step: i32) {
        // SAFETY: wie oben.
        unsafe {
            match step {
                0 => self.view.setAutoScales(true),
                1.. => self.view.zoomIn(None),
                _ => self.view.zoomOut(None),
            }
        }
    }

    /// Sucht im Dokument; liefert die Anzahl der Treffer.
    pub fn find(&mut self, text: &str) -> usize {
        self.at = 0;
        // SAFETY: wie oben.
        unsafe {
            let text = NSString::from_str(text.trim());
            self.found = if text.length() == 0 {
                Vec::new()
            } else {
                // 1 = Groß- und Kleinschreibung egal.
                let options = objc2_foundation::NSStringCompareOptions::CaseInsensitiveSearch;
                self.document.findString_withOptions(&text, options).to_vec()
            };
            let all = objc2_foundation::NSArray::from_retained_slice(&self.found);
            for hit in &self.found {
                hit.setColor(Some(&NSColor::systemYellowColor()));
            }
            self.view.setHighlightedSelections((!self.found.is_empty()).then_some(&all));
        }
        self.show_hit();
        self.found.len()
    }

    /// Springt zum nächsten oder vorigen Treffer und liefert seine Nummer.
    pub fn step(&mut self, forward: bool) -> usize {
        let n = self.found.len();
        if n == 0 {
            return 0;
        }
        self.at = if forward { (self.at + 1) % n } else { (self.at + n - 1) % n };
        self.show_hit();
        self.at + 1
    }

    fn show_hit(&self) {
        if let Some(hit) = self.found.get(self.at) {
            // SAFETY: wie oben.
            unsafe {
                self.view.setCurrentSelection_animate(Some(hit), true);
                self.view.scrollSelectionToVisible(None);
            }
        }
    }

    pub fn print(&self) {
        let info = NSPrintInfo::sharedPrintInfo();
        // SAFETY: Haupt-Thread; öffnet den gewöhnlichen Druckdialog.
        unsafe {
            self.view.printWithInfo_autoRotate_pageScaling(
                &info,
                true,
                PDFPrintScalingMode::PageScaleDownToFit,
            );
        }
    }
}

impl Drop for Pdf {
    fn drop(&mut self) {
        // SAFETY: Pdf wird nur im Haupt-Thread gehalten.
        unsafe { self.view.setDocument(None) };
        self.view.removeFromSuperview();
    }
}

/// Alles, was gerade über der Seite schwebt: Menüs, Auswahllisten, Hinweise.
fn covers(ctx: &Context) -> Vec<Rect> {
    ctx.memory(|m| {
        let layers: Vec<LayerId> =
            m.areas().visible_layer_ids().into_iter().filter(|l| l.order >= Order::Middle).collect();
        layers.iter().filter_map(|l| m.area_rect(l.id)).map(|r| r.expand(3.0)).collect()
    })
}

/// Malt eine Seite als Bild, z. B. für den PDF-Editor.
pub fn render(path: &Path, page: usize, width: f64) -> Option<eframe::egui::ColorImage> {
    use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo};
    use objc2_pdf_kit::PDFDisplayBox;
    let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
    // SAFETY: Alle Objekte gehören nur diesem Aufruf; der Puffer ist groß genug für w × h × 4 Bytes.
    unsafe {
        let document = PDFDocument::initWithURL(PDFDocument::alloc(), &url)?;
        let page = document.pageAtIndex(page)?;
        let bounds = page.boundsForBox(PDFDisplayBox::CropBox);
        let turned = page.rotation() % 180 != 0;
        let (pw, ph) = if turned {
            (bounds.size.height, bounds.size.width)
        } else {
            (bounds.size.width, bounds.size.height)
        };
        let scale = width / pw.max(1.0);
        let (w, h) = (width as usize, (ph * scale).ceil() as usize);
        let mut data = vec![255u8; w * h * 4];
        let space = CGColorSpace::new_device_rgb()?;
        let context = CGBitmapContextCreate(
            data.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )?;
        CGContext::scale_ctm(Some(&context), scale, scale);
        page.drawWithBox_toContext(PDFDisplayBox::CropBox, &context);
        drop(context);
        Some(eframe::egui::ColorImage::from_rgba_premultiplied([w, h], &data))
    }
}
