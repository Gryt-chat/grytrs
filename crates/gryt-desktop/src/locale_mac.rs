//! Dates and times in the user's language on macOS, the way Chrome writes `toLocaleTimeString(undefined, …)`:
//! an ICU skeleton resolved for the first preferred language, which CoreFoundation does with the same CLDR
//! data. `jmm` is `{ hour: "numeric", minute: "2-digit" }`, so "21:47" in Norwegian and "9:47 PM" in en-US.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;

type CFRef = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFLocaleCopyPreferredLanguages() -> CFRef;
    fn CFArrayGetCount(array: CFRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CFRef, index: isize) -> CFRef;
    fn CFLocaleCreate(alloc: CFRef, identifier: CFRef) -> CFRef;
    fn CFDateFormatterCreateDateFormatFromTemplate(alloc: CFRef, template: CFRef, options: usize, locale: CFRef) -> CFRef;
    fn CFDateFormatterCreate(alloc: CFRef, locale: CFRef, date_style: isize, time_style: isize) -> CFRef;
    fn CFDateFormatterSetFormat(formatter: CFRef, format: CFRef);
    fn CFDateFormatterCreateStringWithAbsoluteTime(alloc: CFRef, formatter: CFRef, at: f64) -> CFRef;
    fn CFStringCreateWithBytes(alloc: CFRef, bytes: *const u8, len: isize, encoding: u32, external: u8) -> CFRef;
    fn CFStringGetLength(s: CFRef) -> isize;
    fn CFStringGetMaximumSizeForEncoding(len: isize, encoding: u32) -> isize;
    fn CFStringGetCString(s: CFRef, buffer: *mut u8, size: isize, encoding: u32) -> u8;
    fn CFRetain(cf: CFRef) -> CFRef;
    fn CFRelease(cf: CFRef);
}

const UTF8: u32 = 0x0800_0100;
/// Seconds from 1970 to CoreFoundation's 2001 epoch.
const CF_EPOCH: f64 = 978_307_200.0;

fn cf_string(s: &str) -> CFRef {
    // SAFETY: CoreFoundation copies the bytes; the caller releases the string.
    unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, UTF8, 0) }
}

/// Reads and releases `s`.
fn rust_string(s: CFRef) -> String {
    if s.is_null() {
        return String::new();
    }
    // SAFETY: a live CFString, read into a buffer of the size CoreFoundation asks for, then released.
    unsafe {
        let size = CFStringGetMaximumSizeForEncoding(CFStringGetLength(s), UTF8) + 1;
        let mut buf = vec![0u8; size as usize];
        let ok = CFStringGetCString(s, buf.as_mut_ptr(), size, UTF8) != 0;
        CFRelease(s);
        if !ok {
            return String::new();
        }
        let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[..end]).into_owned()
    }
}

/// The first preferred language, as Electron's `app.getLocale` takes it.
fn language() -> CFRef {
    // SAFETY: CoreFoundation calls on objects made and released here; the returned string is retained.
    unsafe {
        let all = CFLocaleCopyPreferredLanguages();
        let first = if !all.is_null() && CFArrayGetCount(all) > 0 { CFRetain(CFArrayGetValueAtIndex(all, 0)) } else { cf_string("en-US") };
        if !all.is_null() {
            CFRelease(all);
        }
        first
    }
}

/// `skeleton` resolved for `locale`, such as `HH:mm` or `h:mm a`.
fn pattern_for(locale: CFRef, skeleton: &str) -> String {
    let template = cf_string(skeleton);
    // SAFETY: both arguments are live; the result is read and released.
    let pattern = unsafe { CFDateFormatterCreateDateFormatFromTemplate(std::ptr::null(), template, 0, locale) };
    // SAFETY: made above.
    unsafe { CFRelease(template) };
    let pattern = rust_string(pattern);
    // Chrome asks ICU to match the hour's width to the skeleton's: `hour: "numeric"` is "0:24" in nb, not "00:24".
    if skeleton.matches('j').count() == 1 {
        return ["HH", "hh", "kk", "KK"].iter().fold(pattern, |p, two| p.replace(two, &two[..1]));
    }
    pattern
}

#[cfg(test)]
fn pattern(locale: &str, skeleton: &str) -> String {
    let id = cf_string(locale);
    // SAFETY: made and released here.
    let locale = unsafe { CFLocaleCreate(std::ptr::null(), id) };
    let out = pattern_for(locale, skeleton);
    // SAFETY: made above.
    unsafe {
        CFRelease(locale);
        CFRelease(id);
    }
    out
}

thread_local! {
    /// One formatter per skeleton, for the language the app started in.
    static FORMATTERS: RefCell<HashMap<&'static str, usize>> = RefCell::new(HashMap::new());
}

/// `ms` since 1970 in local time, written as `skeleton` is for the user's language.
pub fn format(ms: i64, skeleton: &'static str) -> String {
    let formatter = FORMATTERS.with(|all| {
        *all.borrow_mut().entry(skeleton).or_insert_with(|| {
            let id = language();
            // SAFETY: CoreFoundation calls on objects made here. The formatter is kept for the
            // life of the thread, so it is never released.
            unsafe {
                let locale = CFLocaleCreate(std::ptr::null(), id);
                let f = CFDateFormatterCreate(std::ptr::null(), locale, 0, 0);
                let pattern = cf_string(&pattern_for(locale, skeleton));
                CFDateFormatterSetFormat(f, pattern);
                CFRelease(pattern);
                CFRelease(locale);
                CFRelease(id);
                f as usize
            }
        })
    });
    let at = ms as f64 / 1000.0 - CF_EPOCH;
    // SAFETY: a formatter this thread made; the string is read and released.
    rust_string(unsafe { CFDateFormatterCreateStringWithAbsoluteTime(std::ptr::null(), formatter as CFRef, at) })
}

#[cfg(test)]
mod tests {
    #[test]
    fn skeletons_resolve_as_chrome_writes_them() {
        // CLDR puts a narrow no-break space before the day period, and so does Chrome.
        assert_eq!(super::pattern("en_US", "jmm"), "h:mm\u{202f}a");
        assert_eq!(super::pattern("nb", "jmm"), "H:mm");
        assert_eq!(super::pattern("nb", "jjmm"), "HH:mm");
        assert_eq!(super::pattern("en_US", "yMMMd"), "MMM d, y");
    }
}
