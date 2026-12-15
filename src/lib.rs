mod markdown;
mod page;
#[cfg(feature = "rich")]
mod rich;

pub use markdown::render;
#[cfg(feature = "cli")]
pub use page::{HIGHLIGHT, preview};
pub use page::{Theme, page};

mod ffi {
    use std::ffi::{CStr, CString, c_char};
    use std::ptr::null_mut;

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn mdopen_render(
        markdown: *const c_char,
        full_page: bool,
    ) -> *mut c_char {
        if markdown.is_null() {
            return null_mut();
        }
        let Ok(input) = unsafe { CStr::from_ptr(markdown) }.to_str() else {
            return null_mut();
        };
        let html = if full_page {
            super::page(input, "Markdown", super::Theme::Auto)
        } else {
            super::render(input)
        };
        CString::new(html).map_or(null_mut(), CString::into_raw)
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn mdopen_free(html: *mut c_char) {
        if !html.is_null() {
            drop(unsafe { CString::from_raw(html) });
        }
    }
}
