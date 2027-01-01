//! Ordner in der Seitenleiste des Finders.
//!
//! Apple bietet dafür keine offizielle Schnittstelle mehr an. Die alten Funktionen gibt es aber noch. Sie
//! werden erst zur Laufzeit gesucht; fehlen sie eines Tages, geht nur das Eintragen nicht mehr.

use std::ffi::{CStr, c_void};
use std::path::Path;
use std::ptr::{NonNull, null, null_mut};

use objc2_core_foundation::{CFArray, CFRetained, CFString, CFURL, CFURLPathStyle};

type Ptr = *const c_void;

const NO_UI_NO_MOUNT: u32 = 1 | 2;

fn symbol(name: &CStr) -> Option<*mut c_void> {
    // SAFETY: gültiger Name; das Ergebnis wird auf null geprüft.
    let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    (!found.is_null()).then_some(found)
}

pub struct Sidebar {
    list: Ptr,
    insert: extern "C" fn(Ptr, Ptr, Ptr, Ptr, Ptr, Ptr, Ptr) -> Ptr,
    last: Ptr,
    snapshot: extern "C" fn(Ptr, *mut u32) -> *const CFArray,
    resolve: extern "C" fn(Ptr, u32, *mut Ptr) -> *const CFURL,
    remove: extern "C" fn(Ptr, Ptr) -> i32,
}

impl Sidebar {
    pub fn open() -> Option<Self> {
        // SAFETY: Signaturen aus Apples früherem LSSharedFileList.h; alle Adressen sind geprüft.
        unsafe {
            let create: extern "C" fn(Ptr, Ptr, Ptr) -> Ptr =
                std::mem::transmute(symbol(c"LSSharedFileListCreate")?);
            let favorites = *symbol(c"kLSSharedFileListFavoriteItems")?.cast::<Ptr>();
            let this = Self {
                insert: std::mem::transmute::<
                    *mut c_void,
                    extern "C" fn(Ptr, Ptr, Ptr, Ptr, Ptr, Ptr, Ptr) -> Ptr,
                >(symbol(c"LSSharedFileListInsertItemURL")?),
                last: *symbol(c"kLSSharedFileListItemLast")?.cast::<Ptr>(),
                snapshot: std::mem::transmute::<*mut c_void, extern "C" fn(Ptr, *mut u32) -> *const CFArray>(
                    symbol(c"LSSharedFileListCopySnapshot")?,
                ),
                resolve: std::mem::transmute::<*mut c_void, extern "C" fn(Ptr, u32, *mut Ptr) -> *const CFURL>(
                    symbol(c"LSSharedFileListItemCopyResolvedURL")?,
                ),
                remove: std::mem::transmute::<*mut c_void, extern "C" fn(Ptr, Ptr) -> i32>(symbol(
                    c"LSSharedFileListItemRemove",
                )?),
                list: create(null(), favorites, null()),
            };
            (!this.list.is_null()).then_some(this)
        }
    }

    fn find(&self, folder: &Path, mut found: impl FnMut(Ptr)) {
        let Some(wanted) = url(folder).and_then(|u| u.file_system_path(CFURLPathStyle::CFURLPOSIXPathStyle))
        else {
            return;
        };
        let mut seed = 0;
        let Some(items) = NonNull::new((self.snapshot)(self.list, &raw mut seed).cast_mut()) else { return };
        // SAFETY: „Copy“-Funktionen übergeben den Besitz; Einträge leben so lange wie die Liste.
        unsafe {
            let items = CFRetained::from_raw(items);
            for i in 0..items.count() {
                let item = items.value_at_index(i);
                let at = (self.resolve)(item, NO_UI_NO_MOUNT, null_mut());
                let Some(at) = NonNull::new(at.cast_mut()) else { continue };
                let at = CFRetained::from_raw(at).file_system_path(CFURLPathStyle::CFURLPOSIXPathStyle);
                if at.is_some_and(|at| at.to_string() == wanted.to_string()) {
                    found(item);
                }
            }
        }
    }

    pub fn contains(&self, folder: &Path) -> bool {
        let mut yes = false;
        self.find(folder, |_| yes = true);
        yes
    }

    pub fn add(&self, folder: &Path) -> bool {
        if self.contains(folder) {
            return true;
        }
        let Some(url) = url(folder) else { return false };
        let url: *const CFURL = &raw const *url;
        !(self.insert)(self.list, self.last, null(), null(), url.cast(), null(), null()).is_null()
    }

    pub fn remove(&self, folder: &Path) {
        self.find(folder, |item| {
            (self.remove)(self.list, item);
        });
    }
}

fn url(folder: &Path) -> Option<CFRetained<CFURL>> {
    let path = CFString::from_str(folder.to_str()?);
    CFURL::with_file_system_path(None, Some(&path), CFURLPathStyle::CFURLPOSIXPathStyle, true)
}
