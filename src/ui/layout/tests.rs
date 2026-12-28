//! Declarative window layout: every child control, the page it belongs
//! to, its logical (96-DPI) rectangle, and its text binding.
//!
//! Construction, retranslation, theming, color lookup, and page switching
//! all iterate this one table, so adding a control is a single entry here
//! instead of edits scattered across five handlers. The table is pure data
//! and unit-tested without any window.

use super::super::ids::*;

use super::super::{
    keys::vk_name,
    paint::{create_font, font_spec},
    widgets::wrap_flags,
};
use super::kinds::{Kind, Spec};
use super::page::{CLEANING, CLIENT_H, CLIENT_W, Page};
use super::query::{cards, is_visible, spec};
use super::specs::{SPECS, TAB_TRACK};
use super::state::{MIN_LAYOUT_DPI, fit_layout_dpi, sc, set_dpi};
use crate::i18n::{Language, fill, strings};

#[test]
fn control_ids_are_unique() {
    for (i, a) in SPECS.iter().enumerate() {
        for b in &SPECS[i + 1..] {
            assert_ne!(a.id, b.id, "duplicate control id {}", a.id);
        }
    }
}

#[test]
fn every_control_fits_inside_the_client_area() {
    for s in SPECS {
        let (x, y, w, h) = s.rect;
        // Combo heights include the drop-down list, so only check y.
        let bottom = if s.kind == Kind::Combo { y + 26 } else { y + h };
        assert!(
            x >= 0 && x + w <= CLIENT_W,
            "id {} overflows horizontally",
            s.id
        );
        assert!(
            y >= 0 && bottom <= CLIENT_H,
            "id {} overflows vertically",
            s.id
        );
    }
}

#[test]
fn card_controls_sit_inside_a_card_of_their_page() {
    for s in SPECS.iter().filter(|s| s.on_card) {
        let (x, y, w, h) = s.rect;
        let h = if s.kind == Kind::Combo { 26 } else { h };
        let pages: Vec<(Page, bool)> = if s.scope == CLEANING {
            vec![(Page::Home, true)]
        } else {
            Page::ALL
                .into_iter()
                .filter(|p| s.scope & p.bit() != 0)
                .map(|p| (p, false))
                .collect()
        };
        assert!(!pages.is_empty(), "id {} belongs to no page", s.id);
        for (page, cleaning) in pages {
            let inside = cards(page, cleaning).iter().any(|&(cx, cy, cw, ch)| {
                x >= cx && y >= cy && x + w <= cx + cw && y + h <= cy + ch
            });
            assert!(inside, "id {} is outside every card on {page:?}", s.id);
        }
    }
}

#[test]
fn controls_on_the_same_page_do_not_overlap() {
    let overlaps = |a: &Spec, b: &Spec| {
        let (ax, ay, aw, ah) = a.rect;
        let (bx, by, bw, bh) = b.rect;
        let ah = if a.kind == Kind::Combo { 26 } else { ah };
        let bh = if b.kind == Kind::Combo { 26 } else { bh };
        ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
    };
    for (i, a) in SPECS.iter().enumerate() {
        for b in &SPECS[i + 1..] {
            if a.scope & b.scope != 0 {
                assert!(!overlaps(a, b), "ids {} and {} overlap", a.id, b.id);
            }
        }
    }
}

#[test]
fn save_button_is_reachable_from_both_settings_pages_only() {
    let save = spec(ID_BTN_SAVE).unwrap();
    assert!(is_visible(save.scope, Page::Settings, false));
    assert!(is_visible(save.scope, Page::Advanced, false));
    assert!(!is_visible(save.scope, Page::Home, false));
    assert!(!is_visible(save.scope, Page::History, false));
    // The Keys tab applies each change on its own button.
    assert!(!is_visible(save.scope, Page::Keys, false));
    assert!(!is_visible(save.scope, Page::Settings, true));
}

#[test]
fn cleaning_overlay_hides_tabs_but_keeps_header() {
    let tab = spec(ID_TAB_HOME).unwrap();
    let pill = spec(ID_PILL).unwrap();
    let end = spec(ID_BTN_CLEAN_END).unwrap();
    assert!(!is_visible(tab.scope, Page::Home, true));
    assert!(is_visible(pill.scope, Page::Home, true));
    assert!(is_visible(end.scope, Page::History, true));
    assert!(!is_visible(end.scope, Page::Home, false));
}

#[test]
fn tabs_map_to_pages_and_back() {
    for page in Page::ALL {
        assert_eq!(Page::from_tab_id(page.tab_id()), Some(page));
        assert_eq!(spec(page.tab_id()).unwrap().kind, Kind::Tab);
    }
    assert_eq!(Page::from_tab_id(ID_BTN_SAVE), None);
}

#[test]
fn bound_texts_are_non_empty_in_both_languages() {
    for lang in [Language::Ko, Language::En] {
        let s = strings(lang);
        for spec in SPECS {
            if let Some(text) = spec.text {
                assert!(
                    !text(s).trim().is_empty(),
                    "id {} empty in {lang:?}",
                    spec.id
                );
            }
        }
    }
}

#[test]
fn tabs_sit_side_by_side_inside_the_track() {
    let (tx, ty, tw, th) = TAB_TRACK;
    let mut tabs: Vec<(i32, i32, i32, i32)> = Page::ALL
        .iter()
        .map(|p| spec(p.tab_id()).unwrap().rect)
        .collect();
    tabs.sort();
    for pair in tabs.windows(2) {
        assert_eq!(pair[0].0 + pair[0].2, pair[1].0, "tabs must touch");
    }
    for (x, y, w, h) in tabs {
        assert!(x >= tx && y >= ty && x + w <= tx + tw && y + h <= ty + th);
    }
}

#[test]
fn scaling_rounds_to_nearest_pixel() {
    set_dpi(144);
    assert_eq!(sc(10), 15);
    assert_eq!(sc(CLIENT_W), 720);
    set_dpi(120);
    assert_eq!(sc(10), 13);
    set_dpi(96);
    assert_eq!(sc(17), 17);
}

#[test]
fn window_shrinks_to_fit_short_work_areas() {
    // Frame of a captioned window with a menu bar at 100 % / 150 %.
    let (frame96, frame144) = ((16, 59), (22, 82));
    let client = (CLIENT_W, CLIENT_H);
    // 1920×1080 at 100 %: plenty of room, the system DPI stands.
    assert_eq!(fit_layout_dpi(96, client, frame96, (1920, 1032)), 96);
    // 1366×768 at 100 % (taskbar 40 px): 742 + 59 > 728, so shrink.
    let dpi = fit_layout_dpi(96, client, frame96, (1366, 728));
    assert!(dpi < 96);
    assert!(CLIENT_H * dpi / 96 + frame96.1 <= 728, "{dpi}");
    // 1920×1080 at 150 % (work area 1032 px): 1113 + 82 would not fit.
    let dpi = fit_layout_dpi(144, client, frame144, (1920, 1032));
    assert!((96..144).contains(&dpi), "{dpi}");
    assert!(CLIENT_H * dpi / 96 + frame144.1 <= 1032, "{dpi}");
    // Never below the readable minimum, even on an absurd screen.
    assert_eq!(
        fit_layout_dpi(96, client, frame96, (800, 300)),
        MIN_LAYOUT_DPI
    );
    // Narrow screens shrink by width too.
    assert!(fit_layout_dpi(144, client, frame144, (600, 2000)) < 144);
}

#[test]
fn tab_cycling_follows_the_tabs_on_screen() {
    // SCREEN_ORDER must match the tab buttons' left-to-right placement.
    let mut by_x: Vec<(i32, Page)> = Page::ALL
        .iter()
        .map(|&p| (spec(p.tab_id()).unwrap().rect.0, p))
        .collect();
    by_x.sort_by_key(|(x, _)| *x);
    let on_screen: Vec<Page> = by_x.into_iter().map(|(_, p)| p).collect();
    assert_eq!(on_screen, Page::SCREEN_ORDER.to_vec());
    assert_eq!(Page::Home.cycle(true), Page::History);
    assert_eq!(Page::History.cycle(true), Page::Keys);
    assert_eq!(Page::Advanced.cycle(true), Page::Home);
    assert_eq!(Page::Home.cycle(false), Page::Advanced);
    assert_eq!(Page::Settings.cycle(false), Page::Keys);
}

/// Texts put into a control at run time, with the longest values they are
/// expected to carry.
fn dynamic_texts(lang: Language) -> Vec<(i32, String)> {
    let s = strings(lang);
    let key = "Page Down";
    let mut texts = vec![
        (ID_PILL, s.status_on.to_string()),
        (ID_PILL, s.status_off.to_string()),
        (ID_PILL, s.status_paused.to_string()),
        (ID_PILL, s.status_cleaning.to_string()),
        (ID_HOME_NOTE, s.home_desc.to_string()),
        (ID_HOME_NOTE, s.note_elevated.to_string()),
        (ID_HOME_NOTE, fill(s.note_paused_until_fmt, &["23:59"])),
        (
            ID_HOME_NOTE,
            fill(s.note_suspended_fmt, &["LeagueClient.exe"]),
        ),
        (
            ID_HOME_NOTE,
            fill(s.note_fullscreen_fmt, &["LeagueClient.exe"]),
        ),
        (ID_HOME_NOTE, fill(s.note_hook_restarted_fmt, &["23:59"])),
        (ID_STAT_LAST, fill(s.last_blocked_fmt, &[key, "1000"])),
        (
            ID_STAT_TOP,
            fill(s.top_chattered_fmt, &[key, "12,345", "10.5"]),
        ),
        (ID_HOME_RECO, s.home_reco_wait.to_string()),
        (ID_HOME_RECO, s.home_reco_ok.to_string()),
        (ID_CLEAN_REMAIN, fill(s.clean_remaining_fmt, &["60:00"])),
        (ID_KEYS_ADVICE, s.advice_pick.to_string()),
        (ID_KEYS_ADVICE, fill(s.advice_ok_fmt, &[key])),
        (ID_KEYS_ADVICE, fill(s.advice_overlap_fmt, &[key])),
        (ID_KEYS_ADVICE, fill(s.advice_need_fmt, &[key, "10", "100"])),
        (
            ID_KEYS_ADVICE,
            fill(s.advice_suggest_fmt, &[key, "100", "100", "120"]),
        ),
        (ID_KEYS_ADVICE, fill(s.key_default_fmt, &[key, "1000 ms"])),
        (
            ID_KEYS_ADVICE,
            fill(s.key_saved_fmt, &[key, s.threshold_off]),
        ),
        (ID_SAVE_STATUS, s.status_dirty.to_string()),
        (ID_SAVE_STATUS, s.status_saved.to_string()),
        (
            ID_SAVE_STATUS,
            fill(
                s.status_saved_adjusted_fmt,
                &[&format!("{} 1000", s.card_threshold)],
            ),
        ),
        (ID_FOOTER, fill(s.footer_tray, &["0.10.10"])),
        (ID_FOOTER, fill(s.footer_exit, &["0.10.10"])),
        (ID_REPEAT_KEYS, s.repeat_keys_none.to_string()),
    ];
    for names in [s.home_reco_suggest_fmt, s.home_reco_overlap_fmt] {
        let keys = fill(s.more_keys_fmt, &["Page Down, Space, Enter", "12"]);
        texts.push((ID_HOME_RECO, fill(names, &[&keys])));
    }
    for note in [
        s.history_note_blocked,
        s.history_note_all_off,
        s.history_note_all_on,
        s.history_note_keys,
    ] {
        let count = fill(s.history_count_fmt, &["5000"]);
        texts.push((ID_HIST_INFO, format!("{count} · {note}")));
    }
    // The keys on the list by default are the ones the button is used for.
    let keys = &crate::config::Settings::default().repeat_keys;
    let names: Vec<String> = (0..=255u8)
        .filter(|&vk| keys[vk as usize])
        .map(vk_name)
        .collect();
    assert!(!names.is_empty());
    texts.push((
        ID_REPEAT_KEYS,
        fill(s.repeat_keys_fmt, &[&names.join(", ")]),
    ));
    for name in &names {
        for template in [s.repeat_add_fmt, s.repeat_remove_fmt] {
            texts.push((ID_BTN_REPEAT_KEY, fill(template, &[name])));
        }
    }
    texts
}

/// Every text fits its control in every language, measured with the fonts
/// the window uses. A language whose font is not installed is skipped: the
/// substitute's widths would say nothing.
#[test]
fn every_text_fits_its_control_in_every_language() {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let hdc = CreateCompatibleDC(None);
        let mut problems = Vec::new();
        let mut checked = 0;
        for &lang in Language::ALL {
            let family = match lang {
                Language::Ko => "Malgun Gothic",
                Language::En => "Segoe UI",
                Language::Ja => "Yu Gothic UI",
            };
            if !font_installed(hdc, family) {
                continue;
            }
            let s = strings(lang);
            let texts = SPECS
                .iter()
                .filter_map(|spec| spec.text.map(|t| (spec.id, t(s).to_string())))
                .chain(dynamic_texts(lang));
            for (id, text) in texts {
                let spec = spec(id).unwrap();
                let (_, _, w, h) = spec.rect;
                let (px, weight) = font_spec(spec.kind);
                let font = create_font(px, weight);
                let old = SelectObject(hdc, font.into());
                let mut units: Vec<u16> = text.encode_utf16().collect();
                let mut size = windows::Win32::Foundation::RECT {
                    right: w,
                    ..Default::default()
                };
                let flags = if spec.kind.is_wrapped() {
                    wrap_flags(lang)
                } else {
                    DT_SINGLELINE | DT_NOPREFIX
                };
                let _ = DrawTextW(hdc, &mut units, &mut size, flags | DT_CALCRECT);
                SelectObject(hdc, old);
                let _ = DeleteObject(font.into());
                // Room taken by what is drawn beside the text.
                let margin = match spec.kind {
                    Kind::Toggle | Kind::ToggleLarge => 40 + 12,
                    Kind::Pill => 15 + 16,
                    Kind::Button | Kind::Primary => 8,
                    Kind::Tab => 10,
                    _ => 0,
                };
                checked += 1;
                if size.right > w - margin || size.bottom > h {
                    problems.push(format!(
                        "{lang:?} id {id}: {}x{} in {}x{h}: {text}",
                        size.right,
                        size.bottom,
                        w - margin
                    ));
                }
            }
        }
        let _ = DeleteDC(hdc);
        assert!(problems.is_empty(), "\n{}", problems.join("\n"));
        // Segoe UI ships with every Windows this runs on.
        assert!(checked > 0);
    }
}

fn font_installed(hdc: windows::Win32::Graphics::Gdi::HDC, family: &str) -> bool {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let name: Vec<u16> = family.encode_utf16().chain([0]).collect();
        let font = CreateFontW(
            -12,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            windows::core::PCWSTR(name.as_ptr()),
        );
        let old = SelectObject(hdc, font.into());
        let mut face = [0u16; 64];
        let len = GetTextFaceW(hdc, Some(&mut face)) as usize;
        SelectObject(hdc, old);
        let _ = DeleteObject(font.into());
        let face = String::from_utf16_lossy(&face[..len.saturating_sub(1).min(64)]);
        // The localized name of Malgun Gothic on Korean Windows.
        face == family || (family == "Malgun Gothic" && face == "맑은 고딕")
    }
}

#[test]
fn tab_order_follows_the_screen_on_every_page() {
    for page in Page::ALL {
        let mut last = 0;
        for s in SPECS {
            // Controls on one row differ by a few pixels; rows by more.
            if s.scope == page.bit() && !s.kind.is_static() {
                assert!(s.rect.1 + 12 > last, "id {} comes too late", s.id);
                last = last.max(s.rect.1);
            }
        }
    }
}
