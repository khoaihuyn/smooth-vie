//! Windows keyboard input languages and layouts (classic KLIDs and TSF input methods).
use crate::util::{hwnd, reg_bytes, reg_keys, reg_text, reg_u32, text};
use std::ffi::c_void;
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Globalization::{GetLocaleInfoEx, LCIDToLocaleName};
use windows::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use windows::Win32::UI::Input::KeyboardAndMouse::{ActivateKeyboardLayout, GetKeyboardLayout, GetKeyboardLayoutList, HKL, KLF_SETFORPROCESS};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, PostMessageW, GUITHREADINFO, WM_INPUTLANGCHANGEREQUEST};

#[link(name = "shlwapi", kind = "raw-dylib")]
extern "system" {
    fn SHLoadIndirectString(src: *const u16, out: *mut u16, len: u32, reserved: *mut *mut c_void) -> i32;
}

/// One installed Windows keyboard layout or TSF input method (e.g. `ENG` / `US`, `VIE` / `Vietnamese Telex`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub hkl: isize,
    /// Short 3-letter Windows taskbar code (e.g. `ENG`, `VIE`).
    pub code: String,
    /// Language display name (e.g. `English (United States)`, `Vietnamese`).
    pub language: String,
    /// Keyboard layout or IME name (e.g. `US`, `Vietnamese Telex`).
    pub layout: String,
}

/// `LOCALE_SLOCALIZEDDISPLAYNAME`.
const LOCALE_DISPLAY: u32 = 0x0000_0002;
/// `LOCALE_SISO639LANGNAME2`: 3-letter ISO 639-2 code shown on the Windows 11 taskbar (`ENG`, `VIE`).
const LOCALE_ISO3: u32 = 0x0000_0067;

fn indirect(s: &str) -> String {
    if !s.starts_with('@') {
        return s.to_string();
    }
    let src: Vec<u16> = s.encode_utf16().chain([0]).collect();
    let mut out = [0u16; 256];
    let hr = unsafe { SHLoadIndirectString(src.as_ptr(), out.as_mut_ptr(), out.len() as u32, std::ptr::null_mut()) };
    if hr == 0 {
        text(&out)
    } else {
        String::new()
    }
}

fn locale_name(langid: u16) -> String {
    let mut buf = [0u16; 85];
    unsafe { LCIDToLocaleName(langid as u32, Some(&mut buf), 0) };
    text(&buf)
}

fn locale_info(locale: &str, lctype: u32) -> String {
    if locale.is_empty() {
        return String::new();
    }
    let mut buf = [0u16; 128];
    let n = unsafe { GetLocaleInfoEx(&HSTRING::from(locale), lctype, Some(&mut buf)) };
    if n > 0 {
        text(&buf)
    } else {
        String::new()
    }
}

fn short_code(langid: u16, locale: &str) -> String {
    let iso = locale_info(locale, LOCALE_ISO3);
    if !iso.is_empty() {
        return iso.to_ascii_uppercase();
    }
    let fallback: String = locale.chars().take_while(|c| c.is_ascii_alphabetic()).take(3).collect();
    if !fallback.is_empty() {
        fallback.to_ascii_uppercase()
    } else {
        format!("{langid:04X}")
    }
}

fn multi_sz(bytes: &[u8]) -> Vec<String> {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    units.split(|&u| u == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

fn reg_value_names(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).is_ok() {
            let mut b = [0u16; 256];
            let mut idx = 0u32;
            loop {
                let mut n = b.len() as u32;
                if RegEnumValueW(k, idx, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                    break;
                }
                out.push(String::from_utf16_lossy(&b[..n as usize]));
                idx += 1;
            }
            let _ = RegCloseKey(k);
        }
    }
    out
}

fn klid_display(klid: &str) -> String {
    let path = format!(r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts\{klid}");
    if let Some(d) = reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Display Name") {
        let resolved = indirect(&d);
        if !resolved.is_empty() {
            return resolved;
        }
    }
    reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Text").unwrap_or_default()
}

fn klid_layout_id(klid: &str) -> Option<u16> {
    let path = format!(r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts\{klid}");
    let id = reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Id")?;
    u16::from_str_radix(id.trim(), 16).ok()
}

fn tip_display(langid: u16, tip: &str) -> String {
    // Format: `{CLSID}{PROFILE_GUID}`
    let Some(split) = tip.find("}{") else { return String::new() };
    let clsid = &tip[..=split];
    let profile = &tip[split + 1..];
    let path = format!(r"SOFTWARE\Microsoft\CTF\TIP\{clsid}\LanguageProfile\0x{langid:08x}\{profile}");
    if let Some(d) = reg_text(HKEY_LOCAL_MACHINE, &path, "Display Description") {
        let resolved = indirect(&d);
        if !resolved.is_empty() {
            return resolved;
        }
    }
    reg_text(HKEY_LOCAL_MACHINE, &path, "Description").unwrap_or_default()
}

fn device_layout_name(dev: u16) -> String {
    if dev & 0xF000 == 0xF000 {
        let target = dev & 0x0FFF;
        for key in reg_keys(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts") {
            if klid_layout_id(&key) == Some(target) {
                return klid_display(&key);
            }
        }
    }
    klid_display(&format!("{dev:08X}"))
}

fn loaded_hkls() -> Vec<isize> {
    let mut all = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut all)) };
    all.iter().take(n.max(0) as usize).map(|k| k.0 as isize).collect()
}

/// Enumerate installed keyboard layouts and TSF input methods in Windows' user profile order.
pub fn list() -> Vec<Layout> {
    let hkls = loaded_hkls();
    let mut claimed = vec![false; hkls.len()];
    let mut out = vec![];

    let profile_root = r"Control Panel\International\User Profile";
    let langs = reg_bytes(HKEY_CURRENT_USER, profile_root, "Languages").map(|b| multi_sz(&b)).unwrap_or_default();

    for tag in langs {
        let sub = format!(r"{profile_root}\{tag}");
        let cached_lang = reg_text(HKEY_CURRENT_USER, &sub, "CachedLanguageName").map(|s| indirect(&s)).unwrap_or_default();
        let mut entries: Vec<(u32, String)> = reg_value_names(HKEY_CURRENT_USER, &sub)
            .into_iter()
            .filter(|name| name.contains(':'))
            .map(|name| {
                let order = reg_u32(HKEY_CURRENT_USER, &sub, &name).unwrap_or(u32::MAX);
                (order, name)
            })
            .collect();
        entries.sort_by_key(|(o, _)| *o);

        for (_, entry) in entries {
            let Some((lang_hex, method)) = entry.split_once(':') else { continue };
            let Ok(langid) = u16::from_str_radix(lang_hex, 16) else { continue };
            let loc = locale_name(langid);
            let code = short_code(langid, &loc);
            let language = if !cached_lang.is_empty() { cached_lang.clone() } else { locale_info(&loc, LOCALE_DISPLAY) };

            let (hkl_idx, layout) = if method.starts_with('{') {
                let idx = hkls.iter().enumerate().position(|(i, h)| !claimed[i] && (*h as usize as u16) == langid);
                (idx, tip_display(langid, method))
            } else {
                let klid_low = u32::from_str_radix(method, 16).ok().map(|v| v as u16);
                let subst = klid_layout_id(method).map(|id| 0xF000 | (id & 0x0FFF));
                let exact = hkls.iter().enumerate().position(|(i, h)| {
                    if claimed[i] || (*h as usize as u16) != langid {
                        return false;
                    }
                    let dev = ((*h as usize) >> 16) as u16;
                    klid_low == Some(dev) || subst == Some(dev)
                });
                let idx = exact.or_else(|| hkls.iter().enumerate().position(|(i, h)| !claimed[i] && (*h as usize as u16) == langid));
                (idx, klid_display(method))
            };

            if let Some(i) = hkl_idx {
                claimed[i] = true;
                out.push(Layout { hkl: hkls[i], code, language, layout });
            }
        }
    }

    // Append any loaded HKL that wasn't listed under User Profile.
    for (i, &hkl) in hkls.iter().enumerate() {
        if claimed[i] {
            continue;
        }
        let langid = hkl as usize as u16;
        let dev = ((hkl as usize) >> 16) as u16;
        let loc = locale_name(langid);
        out.push(Layout { hkl, code: short_code(langid, &loc), language: locale_info(&loc, LOCALE_DISPLAY), layout: device_layout_name(dev) });
    }
    out
}

/// Active keyboard layout handle for `target` (or the foreground window when `target == 0`).
pub fn active(target: isize) -> isize {
    unsafe {
        let w = if target != 0 { hwnd(target) } else { GetForegroundWindow() };
        let tid = if w.0.is_null() { 0 } else { GetWindowThreadProcessId(w, None) };
        GetKeyboardLayout(tid).0 as isize
    }
}

/// Switch layout on our own currently focused window so Windows updates the session-wide input language.
pub fn switch_local(smooth_win: isize, hkl: isize) {
    unsafe {
        let _ = ActivateKeyboardLayout(HKL(hkl as _), KLF_SETFORPROCESS);
        if smooth_win != 0 {
            let _ = PostMessageW(Some(hwnd(smooth_win)), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl));
        }
    }
}

/// Ask the previously focused window (or its focused control) to switch to `hkl`.
pub fn switch_window(target: isize, hkl: isize) {
    unsafe {
        let w = if target != 0 { hwnd(target) } else { GetForegroundWindow() };
        if w.0.is_null() {
            return;
        }
        let tid = GetWindowThreadProcessId(w, None);
        let mut gui = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let dest = if tid != 0 && GetGUIThreadInfo(tid, &mut gui).is_ok() && !gui.hwndFocus.0.is_null() { gui.hwndFocus } else { w };
        let _ = PostMessageW(Some(dest), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl));
    }
}

/// Match an active `hkl` to the corresponding entry in `layouts` (exact HKL first, then LANGID).
pub fn find(layouts: &[Layout], hkl: isize) -> Option<&Layout> {
    layouts.iter().find(|l| l.hkl == hkl).or_else(|| {
        let lang = hkl as usize as u16;
        layouts.iter().find(|l| (l.hkl as usize as u16) == lang)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multi_sz_splits_utf16_strings() {
        let raw: Vec<u8> = "en-US\0vi\0\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(multi_sz(&raw), vec!["en-US", "vi"]);
    }
    #[test]
    fn find_matches_exact_then_langid() {
        let a = Layout { hkl: 0x0409_0409, code: "ENG".into(), language: "English".into(), layout: "US".into() };
        let b = Layout { hkl: 0x0409_042A, code: "VIE".into(), language: "Vietnamese".into(), layout: "Vietnamese Telex".into() };
        let list = [a.clone(), b.clone()];
        assert_eq!(find(&list, 0x0409_042A), Some(&b));
        assert_eq!(find(&list, 0xF001_042A), Some(&b));
        assert_eq!(find(&list, 0x0409_0409), Some(&a));
        assert_eq!(find(&list, 0x0411_0411), None);
    }
}
