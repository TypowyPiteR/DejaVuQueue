//! Rozmiar okna jak w kliencie League [zgłoszenie 15, pkt 2]: trzy stałe rozmiary dopasowane do
//! klasy monitora — Full HD 1344×840, WQHD 1792×1120, 4K 2688×1680, każdy dokładnie 70% szerokości
//! ekranu swojej klasy — okno bez swobodnego zmieniania rozmiaru, a interfejs przeskalowany do
//! rozmiaru: układ zaprojektowany raz, dla wysokości 840. Najmniejszy rozmiar to najmniejsze okno,
//! w którym „Gra” (5 na 5) i „Koniec gry” mieszczą się bez pasków przewijania (pomiar
//! z 2026-12-26 wiąże wszystkie ekrany kart na szerokości 1321). Domyślnie rozmiar dla monitora;
//! gdy żaden się nie mieści, okno zostaje swobodne jak dotąd.

use tauri::{PhysicalPosition, PhysicalRect, PhysicalSize};

/// Stały rozmiar okna w pikselach ekranu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
}

/// Trzy rozmiary, od najmniejszego.
pub const SIZES: [WindowSize; 3] = [
    WindowSize {
        width: 1344,
        height: 840,
    },
    WindowSize {
        width: 1792,
        height: 1120,
    },
    WindowSize {
        width: 2688,
        height: 1680,
    },
];

/// Wysokość, dla której zaprojektowany jest interfejs.
const DESIGN_HEIGHT: f64 = 840.0;

/// Obszar roboczy monitora — bez paska zadań.
pub type WorkArea = PhysicalRect<i32, u32>;

impl WindowSize {
    /// Nazwa w ustawieniach, np. `2560x1440`.
    pub fn key(self) -> String {
        format!("{}x{}", self.width, self.height)
    }

    /// Rozmiar o danej nazwie; `None` dla nazwy spoza trzech rozmiarów.
    pub fn from_key(key: &str) -> Option<Self> {
        SIZES.into_iter().find(|size| size.key() == key)
    }
}

/// Czy `size` mieści się na monitorze; brak monitora — żaden rozmiar się nie mieści.
fn fits(size: WindowSize, monitor: Option<PhysicalSize<u32>>) -> bool {
    monitor.is_some_and(|screen| size.width <= screen.width && size.height <= screen.height)
}

/// Rozmiar okna do zastosowania: wybrany w ustawieniach, jeśli mieści się na monitorze; inaczej
/// największy z trzech, który się mieści. `None` — żaden się nie mieści (albo monitor nieznany)
/// i okno zostaje swobodne. `monitor` to rozmiar całego ekranu w pikselach.
pub fn chosen(
    configured: Option<WindowSize>,
    monitor: Option<PhysicalSize<u32>>,
) -> Option<WindowSize> {
    match configured {
        Some(size) if fits(size, monitor) => Some(size),
        _ => SIZES.into_iter().rev().find(|size| fits(*size, monitor)),
    }
}

/// Rozmiary do wyboru w ustawieniach: te, które mieszczą się na monitorze, od najmniejszego.
pub fn offered(monitor: Option<PhysicalSize<u32>>) -> Vec<WindowSize> {
    SIZES
        .into_iter()
        .filter(|size| fits(*size, monitor))
        .collect()
}

/// Rozmiar do zastosowania według ustawień: zapisana nazwa (nieznana nazwa znaczy „automatycznie”)
/// i rozmiar monitora — patrz [`chosen`].
pub fn from_config(
    cfg: &crate::config::Config,
    monitor: Option<PhysicalSize<u32>>,
) -> Option<WindowSize> {
    chosen(
        cfg.window_size.as_deref().and_then(WindowSize::from_key),
        monitor,
    )
}

/// Rozmiar okna w obszarze roboczym: wybrany rozmiar, chyba że jest wyższy niż obszar roboczy
/// (pasek zadań) — wtedy dokładnie obszar roboczy, żeby dolna krawędź okna nie schowała się
/// pod paskiem.
pub fn fit_to_work_area(size: WindowSize, area: &WorkArea) -> PhysicalSize<u32> {
    PhysicalSize::new(
        size.width.min(area.size.width),
        size.height.min(area.size.height),
    )
}

/// Lewy górny róg okna: wyśrodkowany w obszarze roboczym, a gdy okno jest wielkości obszaru —
/// jego róg.
pub fn corner(size: PhysicalSize<u32>, area: &WorkArea) -> PhysicalPosition<i32> {
    let free = |window: u32, screen: u32| {
        (i32::try_from(screen.saturating_sub(window) / 2)).unwrap_or(i32::MAX)
    };
    PhysicalPosition::new(
        area.position.x + free(size.width, area.size.width),
        area.position.y + free(size.height, area.size.height),
    )
}

/// Skala interfejsu: wysokość okna względem projektu, podzielona przez skalę monitora — na
/// monitorze 2560×1440 w skali 100% interfejs jest ×1,33, a w skali Windows 125% — ×1,07
/// (fizycznie zawsze ×1,33).
pub fn zoom_for(window_height: u32, monitor_scale: f64) -> f64 {
    // Skala 0, ujemna albo niefinitywna dawałaby dzielenie przez zero albo bzdurny wynik —
    // liczymy ją jak 100%.
    let scale = if monitor_scale.is_finite() && monitor_scale > 0.0 {
        monitor_scale
    } else {
        1.0
    };
    f64::from(window_height) / DESIGN_HEIGHT / scale
}

/// Dopasowuje okno do rozmiaru: stały rozmiar bez zmieniania i maksymalizacji, wyśrodkowany
/// w obszarze roboczym aktualnego monitora, z przeskalowanym interfejsem. `None` — okno
/// swobodne jak dotąd.
pub fn apply(window: &tauri::WebviewWindow, size: Option<WindowSize>) -> tauri::Result<()> {
    let Some(size) = size else {
        window.unmaximize()?;
        window.set_resizable(true)?;
        window.set_maximizable(true)?;
        return window.set_zoom(1.0);
    };
    let Some(monitor) = window.current_monitor()? else {
        return apply(window, None);
    };
    let area = monitor.work_area();
    let fitted = fit_to_work_area(size, area);
    window.unmaximize()?;
    window.set_resizable(false)?;
    window.set_maximizable(false)?;
    window.set_size(fitted)?;
    window.set_position(corner(fitted, area))?;
    window.set_zoom(zoom_for(fitted.height, monitor.scale_factor()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FHD: WindowSize = SIZES[0];
    const WQHD: WindowSize = SIZES[1];
    const UHD: WindowSize = SIZES[2];

    fn screen(width: u32, height: u32) -> Option<PhysicalSize<u32>> {
        Some(PhysicalSize::new(width, height))
    }

    fn work(x: i32, y: i32, width: u32, height: u32) -> WorkArea {
        PhysicalRect {
            position: PhysicalPosition::new(x, y),
            size: PhysicalSize::new(width, height),
        }
    }

    #[test]
    fn a_size_fits_when_it_is_not_bigger_than_the_screen() {
        assert!(fits(FHD, screen(1920, 1080)));
        assert!(fits(FHD, screen(1344, 840)));
        assert!(!fits(FHD, screen(1343, 840)));
        assert!(!fits(FHD, screen(1344, 839)));
        assert!(!fits(FHD, None));
    }

    #[test]
    fn keys_name_exactly_the_three_sizes() {
        assert_eq!(FHD.key(), "1344x840");
        assert_eq!(WQHD.key(), "1792x1120");
        assert_eq!(UHD.key(), "2688x1680");
        assert_eq!(WindowSize::from_key("1792x1120"), Some(WQHD));
        // Nazwy sprzed korekty rozmiarów (były to rozmiary ekranów): nieznana znaczy „automatycznie”.
        assert_eq!(WindowSize::from_key("1920x1080"), None);
        assert_eq!(WindowSize::from_key("full hd"), None);
        assert_eq!(WindowSize::from_key(""), None);
    }

    #[test]
    fn without_a_choice_the_largest_size_that_fits_the_screen_is_taken() {
        assert_eq!(chosen(None, screen(2560, 1440)), Some(WQHD));
        assert_eq!(chosen(None, screen(3840, 2160)), Some(UHD));
        // Full HD z paskiem zadań nadal mieści rozmiar 1920×1080 (okno dostaje obszar roboczy).
        assert_eq!(chosen(None, screen(1920, 1080)), Some(FHD));
        assert_eq!(chosen(None, screen(1366, 768)), None);
        assert_eq!(chosen(None, None), None);
    }

    #[test]
    fn a_chosen_size_that_does_not_fit_falls_back_like_without_a_choice() {
        assert_eq!(chosen(Some(WQHD), screen(1920, 1080)), Some(FHD));
        assert_eq!(chosen(Some(UHD), screen(2560, 1440)), Some(WQHD));
        assert_eq!(chosen(Some(FHD), screen(1366, 768)), None);
        assert_eq!(chosen(Some(FHD), screen(1920, 1080)), Some(FHD));
    }

    #[test]
    fn the_window_never_reaches_under_the_taskbar() {
        // Rozmiar dla WQHD mieści się w obszarze roboczym WQHD bez dociskania.
        assert_eq!(
            fit_to_work_area(WQHD, &work(0, 0, 2560, 1392)),
            PhysicalSize::new(1792, 1120)
        );
        // Monitor węższy od rozmiaru: dokładnie obszar roboczy, nic pod pasek zadań.
        assert_eq!(
            fit_to_work_area(FHD, &work(0, 0, 1300, 800)),
            PhysicalSize::new(1300, 800)
        );
        // Mniejszy rozmiar na większym monitorze: dokładnie wybrany rozmiar.
        assert_eq!(
            fit_to_work_area(FHD, &work(0, 0, 2560, 1392)),
            PhysicalSize::new(1344, 840)
        );
    }

    #[test]
    fn the_interface_scales_with_the_window_height_and_the_monitor_scale() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(near(zoom_for(840, 1.0), 1.0));
        assert!(near(zoom_for(1120, 1.0), 4.0 / 3.0));
        assert!(near(zoom_for(1680, 1.0), 2.0));
        // Windows w skali 125% na 2560×1440: fizycznie nadal ×1,33.
        assert!(near(zoom_for(1120, 1.25), (4.0 / 3.0) / 1.25));
        // Okno ściśnięte obszarem roboczym: interfejs proporcjonalnie mniejszy.
        assert!(near(zoom_for(800, 1.0), 800.0 / 840.0));
    }

    #[test]
    fn a_zero_or_broken_monitor_scale_counts_as_one() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        // Skala 0 dawałaby nieskończoność (dzielenie przez zero) — ma znaczyć 100%.
        assert!(near(zoom_for(840, 0.0), 1.0));
        assert!(near(zoom_for(1120, 0.0), 4.0 / 3.0));
        assert!(near(zoom_for(840, -1.5), 1.0));
        assert!(near(zoom_for(840, f64::NAN), 1.0));
        assert!(near(zoom_for(840, f64::INFINITY), 1.0));
        assert!(near(zoom_for(840, f64::NEG_INFINITY), 1.0));
    }

    #[test]
    fn offered_sizes_are_the_ones_that_fit_the_screen_from_the_smallest() {
        assert_eq!(offered(screen(2560, 1440)), vec![FHD, WQHD]);
        assert_eq!(offered(screen(3840, 2160)), vec![FHD, WQHD, UHD]);
        assert_eq!(offered(screen(1366, 768)), Vec::new());
        assert_eq!(offered(None), Vec::new());
    }

    #[test]
    fn the_configured_choice_is_read_by_name_and_an_unknown_one_means_automatic() {
        let mut cfg = crate::config::Config::default();
        let wqhd = screen(2560, 1440);
        assert_eq!(from_config(&cfg, wqhd), Some(WQHD));
        cfg.window_size = Some("1344x840".to_string());
        assert_eq!(from_config(&cfg, wqhd), Some(FHD));
        // Wybór większy niż ekran albo nieznana nazwa: największy mieszczący się.
        cfg.window_size = Some("2688x1680".to_string());
        assert_eq!(from_config(&cfg, wqhd), Some(WQHD));
        // Nazwa sprzed korekty rozmiarów: nieznana → automatycznie.
        cfg.window_size = Some("1920x1080".to_string());
        assert_eq!(from_config(&cfg, wqhd), Some(WQHD));
    }

    #[test]
    fn the_window_is_centred_in_the_work_area_or_at_its_corner() {
        let area = work(0, 0, 2560, 1392);
        assert_eq!(
            corner(PhysicalSize::new(1792, 1120), &area),
            PhysicalPosition::new(384, 136)
        );
        assert_eq!(
            corner(PhysicalSize::new(2560, 1392), &area),
            PhysicalPosition::new(0, 0)
        );
        // Monitor położony na lewo i niżej: wyśrodkowanie w obszarze roboczym tego monitora.
        let left = work(-1920, 135, 1920, 1032);
        assert_eq!(
            corner(PhysicalSize::new(1344, 840), &left),
            PhysicalPosition::new(-1632, 231)
        );
    }
}
