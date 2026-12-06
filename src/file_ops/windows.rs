use std::{cell::RefCell, io, path::Path};
use windows::{
    Win32::{
        Foundation::{E_ABORT, E_FAIL},
        Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::Shell::*,
    },
    core::{ComObject, Error, HRESULT, HSTRING, PCWSTR, Ref, Result, implement},
};

// An absolute Shell item ID identifies a particular recycled file even when several
// files with the same original name and location are in the Recycle Bin.
pub(super) type TrashId = Vec<u8>;

pub(super) fn move_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    unsafe {
        MoveFileExW(
            &HSTRING::from(from.as_os_str()),
            &HSTRING::from(to.as_os_str()),
            MOVE_FILE_FLAGS(0),
        )
    }
    .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xffff))
}

pub(super) fn copy_file(from: &Path, to: &Path, preserve_link: bool) -> io::Result<()> {
    if preserve_link && from.symlink_metadata()?.is_symlink() {
        return std::os::windows::fs::symlink_file(std::fs::read_link(from)?, to);
    }
    std::fs::copy(from, to).map(|_| ())
}

fn shell_operation<T>(
    run: impl FnOnce(IFileOperation) -> Result<T>,
) -> std::result::Result<T, String> {
    // Each operation runs on a fresh worker thread. Drop all COM objects before uninitializing.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }.map_err(|e| e.to_string())?;
    let result =
        unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER) }.and_then(run);
    unsafe { CoUninitialize() };
    result.map_err(|e| e.to_string())
}

fn shell_item(path: &Path) -> Result<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None) }
}

pub(super) fn trash(path: &Path) -> std::result::Result<TrashId, String> {
    shell_operation(|op| unsafe {
        let sink = ComObject::new(Progress::default());
        let observer: IFileOperationProgressSink = sink.to_interface();
        op.SetOperationFlags(
            FOFX_RECYCLEONDELETE
                | FOFX_EARLYFAILURE
                | FOF_NOERRORUI
                | FOF_SILENT
                | FOF_NOCONFIRMATION,
        )?;
        op.DeleteItem(&shell_item(path)?, &observer)?;
        op.PerformOperations()?;
        sink.recycled.take().ok_or_else(|| {
            Error::new(
                E_FAIL,
                "Windows could not move this image to the Recycle Bin.",
            )
        })
    })
}

pub(super) fn restore(id: &TrashId, target: &Path) -> std::result::Result<(), String> {
    shell_operation(|op| unsafe {
        let recycled: IShellItem = SHCreateItemFromIDList(id.as_ptr().cast())?;
        let folder = shell_item(target.parent().ok_or(E_FAIL)?)?;
        let name = HSTRING::from(target.file_name().ok_or(E_FAIL)?);
        let sink = ComObject::new(Progress::default());
        let observer: IFileOperationProgressSink = sink.to_interface();
        op.SetOperationFlags(FOFX_EARLYFAILURE | FOF_NOERRORUI | FOF_SILENT)?;
        op.MoveItem(&recycled, &folder, &name, &observer)?;
        op.PerformOperations()?;
        sink.restored
            .take()
            .ok_or_else(|| Error::new(E_ABORT, "Restore was cancelled."))?
    })
}

#[implement(IFileOperationProgressSink)]
#[derive(Default)]
struct Progress {
    recycled: RefCell<Option<TrashId>>,
    restored: RefCell<Option<Result<()>>>,
}

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Progress_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<'_, IShellItem>) -> Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            return Err(Error::new(
                E_ABORT,
                "This location does not support the Recycle Bin.",
            ));
        }
        Ok(())
    }

    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        result: HRESULT,
        new: Ref<'_, IShellItem>,
    ) -> Result<()> {
        result.ok()?;
        unsafe {
            let pidl = SHGetIDListFromObject(new.ok()?)?;
            let len = ILGetSize(Some(pidl)) as usize;
            let bytes = std::slice::from_raw_parts(pidl.cast(), len).to_vec();
            CoTaskMemFree(Some(pidl.cast()));
            self.recycled.replace(Some(bytes));
        }
        Ok(())
    }

    fn PreMoveItem(
        &self,
        flags: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> Result<()> {
        if flags & TSF_OVERWRITE_EXIST.0 as u32 != 0 {
            return Err(Error::new(E_ABORT, "Another item already uses this name."));
        }
        Ok(())
    }

    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        status: HRESULT,
        new: Ref<'_, IShellItem>,
    ) -> Result<()> {
        self.restored
            .replace(Some(status.ok().and_then(|_| new.ok().map(|_| ()))));
        Ok(())
    }
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}
