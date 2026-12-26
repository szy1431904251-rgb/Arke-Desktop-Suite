use super::*;
use windows::Win32::{
    Media::Audio::{Endpoints::IAudioEndpointVolume, *},
    System::Com::*,
};
pub(super) fn audio(value: Option<u32>, mute: bool) -> Option<(u32, bool)> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> windows::core::Result<_> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            if let Some(v) = value {
                endpoint.SetMasterVolumeLevelScalar(v.min(100) as f32 / 100., null())?;
            }
            if mute {
                endpoint.SetMute(!endpoint.GetMute()?.as_bool(), null())?;
            }
            Ok((
                (endpoint.GetMasterVolumeLevelScalar()? * 100.).round() as u32,
                endpoint.GetMute()?.as_bool(),
            ))
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result.ok()
    }
}
pub(super) fn screen(w: usize, m: usize, value: Option<u32>) {
    std::thread::spawn(move || unsafe {
        let result = brightness(m, value).unwrap_or(101);
        PostMessageW(w as HWND, DONE, result as usize, 0);
    });
}
fn brightness(m: usize, value: Option<u32>) -> Option<u32> {
    unsafe {
        let mut count = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(m as HMONITOR, &mut count) == 0 || count != 1 {
            return None;
        }
        let mut physical = PHYSICAL_MONITOR::default();
        if GetPhysicalMonitorsFromHMONITOR(m as HMONITOR, 1, &mut physical) == 0 {
            return None;
        }
        let h = physical.hPhysicalMonitor;
        let result = (|| {
            let (mut low, mut cur, mut high) = (0, 0, 0);
            if GetMonitorBrightness(h, &mut low, &mut cur, &mut high) == 0
                || low >= high
                || !(low..=high).contains(&cur)
            {
                return None;
            }
            if let Some(v) = value {
                if SetMonitorBrightness(h, physical_value(low, high, v)?) == 0
                    || GetMonitorBrightness(h, &mut low, &mut cur, &mut high) == 0
                    || low >= high
                    || !(low..=high).contains(&cur)
                {
                    return None;
                }
            }
            Some((((cur - low) as u64 * 100) / (high - low) as u64) as u32)
        })();
        DestroyPhysicalMonitors(1, &physical);
        result
    }
}
pub(super) fn set(w: HWND, i: usize, value: u32) {
    if i == 0 {
        let audio = audio(Some(value), false);
        PANEL.with_borrow_mut(|p| {
            if let Some(p) = p {
                p.audio = audio;
            }
        });
    } else {
        let monitor = PANEL.with_borrow_mut(|p| {
            let p = p.as_mut()?;
            if p.busy || p.light.is_none() {
                return None;
            }
            p.busy = true;
            Some(p.monitor)
        });
        if let Some(m) = monitor {
            screen(w as usize, m, Some(value));
        }
    }
    unsafe {
        InvalidateRect(w, null(), 0);
    }
}
pub(super) fn rail(r: RECT, u: i32) -> (i32, i32) {
    (r.left + u, r.right - u / 3)
}
pub(super) fn draw(dc: HDC, p: &Panel, i: usize, r: RECT, _font: HFONT, symbol: HFONT) {
    let val = if i == 0 {
        p.audio.map(|a| a.0)
    } else {
        p.light
    };
    let muted = p.audio.is_some_and(|a| a.1);
    let name = if i == 0 {
        if muted {
            "音量 · 已静音"
        } else {
            "音量"
        }
    } else {
        "亮度"
    };
    let glyph = if i == 3 {
        "\u{e706}"
    } else if muted {
        "\u{e74f}"
    } else {
        "\u{e767}"
    };
    let u = p.unit;
    let (l, end) = rail(r, u);
    let y = r.bottom - u / 3;
    let accent = if i == 0 { 0xffadbc } else { 0x8cd4ff };
    label(dc, symbol, accent, glyph, RECT { right: l, ..r });
    let top = RECT {
        left: l,
        bottom: y - u / 6,
        ..r
    };
    let current = p.drag.filter(|(j, _)| *j == i).map(|(_, v)| v).or(val);
    let value = if let Some(v) = current {
        format!("{v}%")
    } else if i == 3 && p.busy {
        "读取中".into()
    } else {
        "打开设置".into()
    };
    unsafe {
        SetTextColor(dc, 0xfff5ef);
        let mut a = top;
        DrawTextW(
            dc,
            wide(name).as_ptr(),
            -1,
            &mut a,
            DT_VCENTER | DT_SINGLELINE,
        );
        a.right = end;
        DrawTextW(
            dc,
            wide(&value).as_ptr(),
            -1,
            &mut a,
            DT_VCENTER | DT_RIGHT | DT_SINGLELINE,
        );
    }
    let track = RECT {
        left: l,
        right: end,
        top: y - 3,
        bottom: y + 3,
    };
    tile(dc, 0x655950, track, 6);
    if let Some(v) = current {
        let x = l + ((end - l) * v as i32) / 100;
        tile(dc, accent, RECT { right: x, ..track }, 6);
        tile(
            dc,
            0xfffafa,
            RECT {
                left: x - 7,
                right: x + 7,
                top: y - 7,
                bottom: y + 7,
            },
            14,
        );
    }
}
