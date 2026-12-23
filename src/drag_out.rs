//! Offer only an explicitly dragged, saved local file and only for copying.
//! No implicit export to disk, no archive extraction, no move or delete.
use std::path::Path;
impl super::Viewer {
    pub(super) fn drag_original(&mut self) {
        let Some(path) = self.file.as_deref() else {
            return;
        };
        if self.image_dialog_open() || self.in_archive() || self.loading || !path.is_file() {
            return;
        }
        if self.has_pixel_edits() || self.canvas.angle != 0. {
            self.report(Err(crate::i18n::tr("Save changes before dragging").into()));
            return;
        }
        if let Err(error) = start(path) {
            self.report(Err(error));
        }
    }
}
#[cfg(target_os = "macos")]
fn start(path: &Path) -> Result<(), String> {
    use objc2::{
        AnyThread, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::ProtocolObject,
    };
    use objc2_app_kit::{
        NSApplication, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession,
        NSDraggingSource, NSWorkspace,
    };
    use objc2_foundation::{
        MainThreadMarker, NSArray, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSURL,
    };
    define_class!(
        // SAFETY: stateless NSObject, only accessed on the main thread.
        #[unsafe(super=NSObject)]
        #[thread_kind=MainThreadOnly]
        #[name = "SeyirFileDragSource"]
        struct Source;
        unsafe impl NSObjectProtocol for Source {}
        unsafe impl NSDraggingSource for Source {
            #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
            fn allowed(
                &self,
                _session: &NSDraggingSession,
                _context: NSDraggingContext,
            ) -> NSDragOperation {
                NSDragOperation::Copy
            }
        }
    );
    let err = "Cannot start file drag";
    let mtm = MainThreadMarker::new().ok_or(err)?;
    let window = NSApplication::sharedApplication(mtm)
        .keyWindow()
        .ok_or(err)?;
    let event = window.currentEvent().ok_or(err)?;
    let url = NSURL::from_file_path(path).ok_or(err)?;
    let item = NSDraggingItem::initWithPasteboardWriter(
        NSDraggingItem::alloc(),
        ProtocolObject::from_ref(&*url),
    );
    let pt = window.mouseLocationOutsideOfEventStream();
    let frame = NSRect::new(NSPoint::new(pt.x - 24., pt.y - 24.), NSSize::new(48., 48.));
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&*url.path().ok_or(err)?);
    // SAFETY: Contents is a valid NSImage and this class inherits NSObject's new.
    unsafe {
        item.setDraggingFrame_contents(frame, Some(&icon));
    }
    thread_local! {static SOURCE:std::cell::OnceCell<Retained<Source>>=const{std::cell::OnceCell::new()};}
    SOURCE.with(|source| {
        let source = source.get_or_init(|| unsafe { msg_send![Source::alloc(mtm), init] });
        let items = NSArray::from_retained_slice(&[item]);
        window.beginDraggingSessionWithItems_event_source(
            &items,
            &event,
            ProtocolObject::from_ref(&**source),
        );
    });
    Ok(())
}

#[cfg(windows)]
fn start(path: &Path) -> Result<(), String> {
    use windows::{
        Win32::{
            System::{
                Com::IDataObject,
                Ole::{DROPEFFECT_COPY, OleInitialize, OleUninitialize},
            },
            UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop},
        },
        core::HSTRING,
    };
    // SAFETY: Enter OLE on this window thread and balance every successful
    // initialization after the shell's modal drag loop and COM releases.
    unsafe { OleInitialize(None) }.map_err(|e| e.to_string())?;
    let result = (|| -> windows::core::Result<()> {
        let file = HSTRING::from(path.as_os_str());
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(&file, None)?;
            let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
            SHDoDragDrop(None, &data, None, DROPEFFECT_COPY)?;
        }
        Ok(())
    })();
    unsafe { OleUninitialize() };
    result.map_err(|e| e.to_string())
}
