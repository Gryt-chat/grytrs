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
const CF_EPOCH: f64 = 978_307_200.0;

fn cf_string(s: &str) -> CFRef {
    // SAFETY: CoreFoundation copies the bytes; the caller releases the string.
    unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, UTF8, 0) }
}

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

pub fn preferred() -> Vec<String> {
    // SAFETY: CoreFoundation calls on objects made and released here; each string is retained for rust_string to release.
    unsafe {
        let all = CFLocaleCopyPreferredLanguages();
        if all.is_null() {
            return Vec::new();
        }
        let out = (0..CFArrayGetCount(all)).map(|i| rust_string(CFRetain(CFArrayGetValueAtIndex(all, i)))).collect();
        CFRelease(all);
        out
    }
}

// The app's language with the system's region, which is what picks 12 or 24 hours.
fn locale_id(code: &str, system: Option<&str>) -> String {
    let system = system.unwrap_or("en-US");
    let base = |c: &str| c.split('-').next().unwrap_or_default().to_string();
    if base(code) == base(system) {
        return system.to_string();
    }
    match system.split('-').skip(1).find(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_uppercase())) {
        Some(region) => format!("{}-{region}", base(code)),
        None => code.to_string(),
    }
}

fn pattern_for(locale: CFRef, skeleton: &str) -> String {
    let template = cf_string(skeleton);
    // SAFETY: both arguments are live; the result is read and released.
    let pattern = unsafe { CFDateFormatterCreateDateFormatFromTemplate(std::ptr::null(), template, 0, locale) };
    // SAFETY: made above.
    unsafe { CFRelease(template) };
    let pattern = rust_string(pattern);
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
    static FORMATTERS: RefCell<HashMap<(&'static str, &'static str), usize>> = RefCell::new(HashMap::new());
}

pub fn format(ms: i64, skeleton: &'static str) -> String {
    let code = gryt_core::lang::code();
    let formatter = FORMATTERS.with(|all| {
        *all.borrow_mut().entry((code, skeleton)).or_insert_with(|| {
            let id = cf_string(&locale_id(code, preferred().first().map(String::as_str)));
            // SAFETY: CoreFoundation calls on objects made here; the formatter lives as long as the thread and is never released.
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
    fn dates_take_the_apps_language_and_the_systems_region() {
        use super::locale_id;
        assert_eq!(locale_id("nb", Some("nb-NO")), "nb-NO");
        assert_eq!(locale_id("nb", Some("en-US")), "nb-US");
        assert_eq!(locale_id("en", Some("zh-Hans-CN")), "en-CN");
        assert_eq!((locale_id("en", None), locale_id("nb", Some("en"))), ("en-US".into(), "nb".into()));
    }

    #[test]
    fn skeletons_resolve_as_chrome_writes_them() {
        // CLDR puts a narrow no-break space before the day period, and so does Chrome.
        assert_eq!(super::pattern("en_US", "jmm"), "h:mm\u{202f}a");
        assert_eq!(super::pattern("nb", "jmm"), "H:mm");
        assert_eq!(super::pattern("nb", "jjmm"), "HH:mm");
        assert_eq!(super::pattern("en_US", "yMMMd"), "MMM d, y");
    }
}
