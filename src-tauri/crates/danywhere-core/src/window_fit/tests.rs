use super::*;

/// The main window's smallest size, in logical pixels, plus a frame: what
/// the app hands the rule on Windows (720 × 600 inside, 16 × 39 of frame).
const MIN: (f64, f64) = (736.0, 639.0);

fn screen(x: f64, y: f64, width: f64, height: f64, scale: f64) -> Screen {
    Screen {
        free: Rect::new(x, y, width, height),
        scale,
    }
}

fn assert_inside(result: &Rect, screen: &Screen) {
    assert!(
        screen.free.contains(result),
        "{result:?} is not wholly inside {:?}",
        screen.free
    );
}

#[test]
fn window_from_the_windows_report_fits_above_the_taskbar() {
    // Seen on Windows at 1024 × 768, its taskbar from y 720 on.
    let screens = [screen(0.0, 0.0, 1024.0, 720.0, 1.0)];
    let result = fit(Rect::new(130.0, 129.0, 736.0, 639.0), MIN, &screens, 0);
    assert_inside(&result, &screens[0]);
    // Moved up only, by as little as takes; not made smaller.
    assert_eq!(result, Rect::new(130.0, 81.0, 736.0, 639.0));
}

#[test]
fn window_stored_on_a_screen_that_is_gone_comes_to_the_main_screen() {
    let screens = [screen(0.0, 0.0, 1024.0, 720.0, 1.0)];
    let result = fit(Rect::new(2200.0, 300.0, 736.0, 639.0), MIN, &screens, 0);
    assert_inside(&result, &screens[0]);
    assert_eq!(result, Rect::new(288.0, 81.0, 736.0, 639.0));
}

#[test]
fn window_beside_every_screen_goes_to_the_main_one_not_the_first() {
    let screens = [
        screen(-1280.0, 0.0, 1280.0, 1000.0, 1.0),
        screen(0.0, 0.0, 1920.0, 1040.0, 1.0),
    ];
    let result = fit(Rect::new(-4000.0, -900.0, 736.0, 639.0), MIN, &screens, 1);
    assert_inside(&result, &screens[1]);
    assert_eq!(result, Rect::new(0.0, 0.0, 736.0, 639.0));
}

#[test]
fn window_left_of_a_dock_on_the_left_moves_right_of_it() {
    // macOS, points: a Dock of 80 on the left, the menu bar of 25 above.
    let screens = [screen(80.0, 25.0, 944.0, 743.0, 1.0)];
    let result = fit(
        Rect::new(10.0, 60.0, 720.0, 628.0),
        (720.0, 628.0),
        &screens,
        0,
    );
    assert_inside(&result, &screens[0]);
    assert_eq!(result, Rect::new(80.0, 60.0, 720.0, 628.0));
}

#[test]
fn window_under_a_menu_bar_moves_below_it() {
    let screens = [screen(0.0, 38.0, 1024.0, 730.0, 1.0)];
    let result = fit(
        Rect::new(152.0, 0.0, 720.0, 628.0),
        (720.0, 628.0),
        &screens,
        0,
    );
    assert_inside(&result, &screens[0]);
    assert_eq!(result, Rect::new(152.0, 38.0, 720.0, 628.0));
}

#[test]
fn window_on_two_screens_goes_to_the_one_holding_most_of_it() {
    let screens = [
        screen(0.0, 0.0, 1920.0, 1040.0, 1.0),
        screen(1920.0, 0.0, 1920.0, 1040.0, 1.0),
    ];
    // 100 of its width on the first screen, the rest on the second.
    let result = fit(Rect::new(1820.0, 100.0, 736.0, 639.0), MIN, &screens, 0);
    assert_inside(&result, &screens[1]);
    assert_eq!(result, Rect::new(1920.0, 100.0, 736.0, 639.0));
}

#[test]
fn window_too_tall_at_scale_1_25_is_made_smaller_only_in_height() {
    // Windows, physical pixels: a 1280 × 1024 screen at 125 %, a taskbar of
    // 60, and a window from a larger screen.
    let screens = [screen(0.0, 0.0, 1280.0, 964.0, 1.25)];
    let result = fit(Rect::new(100.0, 50.0, 1000.0, 1100.0), MIN, &screens, 0);
    assert_inside(&result, &screens[0]);
    assert_eq!(result, Rect::new(100.0, 0.0, 1000.0, 964.0));
}

#[test]
fn window_smallest_size_counts_at_the_scale_of_its_screen() {
    // Windows, physical pixels: a screen at 100 % left, one at 150 % right
    // whose free part is smaller than the window's smallest size there
    // (736 × 639 logical = 1104 × 958.5 physical).
    let screens = [
        screen(0.0, 0.0, 1920.0, 1040.0, 1.0),
        screen(1920.0, 0.0, 1366.0, 728.0, 1.5),
    ];
    let result = fit(Rect::new(2000.0, 100.0, 1200.0, 1000.0), MIN, &screens, 0);
    assert_eq!(result, Rect::new(2000.0, 0.0, 1200.0, 958.5));
    // Too tall even so: its upper left corner is in the free part.
    assert!(screens[1]
        .free
        .contains(&Rect::new(result.x, result.y, 1.0, 1.0)));
}

#[test]
fn window_at_scale_2_beside_a_screen_at_scale_1() {
    // Windows, physical pixels: 2560 × 1600 at 200 % left of a 1024 × 768 at
    // 100 % whose taskbar takes 48.
    let screens = [
        screen(-2560.0, 0.0, 2560.0, 1504.0, 2.0),
        screen(0.0, 0.0, 1024.0, 720.0, 1.0),
    ];
    // From the large screen, mostly on the small one now.
    let wanted = Rect::new(-200.0, 200.0, 1472.0, 1278.0);
    let result = fit(wanted, MIN, &screens, 1);
    assert_inside(&result, &screens[1]);
    assert_eq!(result, Rect::new(0.0, 0.0, 1024.0, 720.0));
    // On the large screen its smallest size is twice as large.
    let result = fit(Rect::new(-2400.0, 0.0, 3000.0, 2000.0), MIN, &screens, 1);
    assert_eq!(result, Rect::new(-2560.0, 0.0, 2560.0, 1504.0));
    let small = [screen(0.0, 0.0, 1280.0, 1000.0, 2.0)];
    let result = fit(Rect::new(10.0, 10.0, 1500.0, 1300.0), MIN, &small, 0);
    assert_eq!(result, Rect::new(0.0, 0.0, 1472.0, 1278.0));
}

#[test]
fn window_on_a_free_part_smaller_than_its_smallest_size_shows_its_corner() {
    let screens = [screen(0.0, 24.0, 640.0, 456.0, 1.0)];
    let result = fit(Rect::new(100.0, 100.0, 736.0, 639.0), MIN, &screens, 0);
    assert_eq!(result, Rect::new(0.0, 24.0, 736.0, 639.0));
}

#[test]
fn window_larger_than_wanted_is_never_made() {
    // A window smaller than its smallest size (an older, smaller minimum)
    // isn't made larger.
    let screens = [screen(0.0, 0.0, 600.0, 500.0, 1.0)];
    let result = fit(Rect::new(50.0, 50.0, 700.0, 520.0), MIN, &screens, 0);
    assert_eq!(result, Rect::new(0.0, 0.0, 700.0, 520.0));
}

#[test]
fn window_without_screens_stays_as_wanted() {
    let wanted = Rect::new(130.0, 129.0, 736.0, 639.0);
    assert_eq!(fit(wanted, MIN, &[], 0), wanted);
}

#[test]
fn window_main_screen_index_past_the_list_takes_the_last_screen() {
    let screens = [screen(0.0, 0.0, 1024.0, 720.0, 1.0)];
    assert_eq!(
        screen_for(&Rect::new(5000.0, 0.0, 10.0, 10.0), &screens, 3),
        Some(0)
    );
}

/// A small generator of made-up numbers, the same on every run.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A number in `from..to`, whole or with a fraction (scaled pixels).
    fn between(&mut self, from: f64, to: f64) -> f64 {
        let value = from + self.next() * (to - from);
        if self.next() < 0.5 {
            value.floor()
        } else {
            value
        }
    }
}

fn made_up_screens(numbers: &mut Numbers) -> Vec<Screen> {
    let count = 1 + (numbers.next() * 3.0) as usize;
    let mut x = numbers.between(-4000.0, 0.0);
    (0..count)
        .map(|_| {
            let width = numbers.between(800.0, 3840.0);
            let screen = screen(
                x + numbers.between(0.0, 80.0),
                numbers.between(-1200.0, 1200.0),
                width,
                numbers.between(600.0, 2160.0),
                [1.0, 1.25, 1.5, 1.75, 2.0][(numbers.next() * 5.0) as usize],
            );
            x += width + 100.0;
            screen
        })
        .collect()
}

#[test]
fn window_that_fits_comes_out_unchanged_for_a_hundred_made_up_ones() {
    let mut numbers = Numbers(54);
    for case in 0..100 {
        let screens = made_up_screens(&mut numbers);
        let screen = screens[(numbers.next() * screens.len() as f64) as usize];
        let free = screen.free;
        let width = numbers.between(1.0, free.width);
        let height = numbers.between(1.0, free.height);
        let wanted = Rect::new(
            free.x + numbers.next() * (free.width - width),
            free.y + numbers.next() * (free.height - height),
            width,
            height,
        );
        assert!(free.contains(&wanted), "case {case}: made up wrong");
        let primary = (numbers.next() * screens.len() as f64) as usize;
        let result = fit(wanted, MIN, &screens, primary);
        // To the pixel: the very same numbers.
        assert!(
            result.x.to_bits() == wanted.x.to_bits()
                && result.y.to_bits() == wanted.y.to_bits()
                && result.width.to_bits() == wanted.width.to_bits()
                && result.height.to_bits() == wanted.height.to_bits(),
            "case {case}: {wanted:?} came out as {result:?}"
        );
    }
}

#[test]
fn window_that_doesnt_fit_comes_out_inside_whenever_its_smallest_size_does() {
    let mut numbers = Numbers(768);
    for case in 0..500 {
        let screens = made_up_screens(&mut numbers);
        let wanted = Rect::new(
            numbers.between(-6000.0, 6000.0),
            numbers.between(-3000.0, 3000.0),
            numbers.between(700.0, 4000.0),
            numbers.between(600.0, 3000.0),
        );
        let primary = (numbers.next() * screens.len() as f64) as usize;
        let result = fit(wanted, MIN, &screens, primary);
        let index = screen_for(&wanted, &screens, primary).expect("a screen");
        let screen = screens[index];
        let smallest = (MIN.0 * screen.scale, MIN.1 * screen.scale);
        // Never larger than wanted, never smaller than needed.
        assert!(result.width <= wanted.width && result.height <= wanted.height);
        assert!(result.width >= smallest.0.min(wanted.width), "case {case}");
        assert!(
            result.height >= smallest.1.min(wanted.height),
            "case {case}"
        );
        if smallest.0 <= screen.free.width && smallest.1 <= screen.free.height {
            assert_inside(&result, &screen);
        } else {
            // Its upper left corner can be reached.
            assert!(result.x >= screen.free.x && result.x < screen.free.right());
            assert!(result.y >= screen.free.y && result.y < screen.free.bottom());
        }
    }
}

fn state(looked_at: bool, maximized: bool, full_screen: bool) -> WindowState {
    WindowState {
        looked_at,
        maximized,
        full_screen,
    }
}

#[test]
fn window_maximized_and_hidden_in_the_tray_is_not_fitted() {
    // On Windows its outer rectangle reaches past the free part on every
    // side; fitting it would set its size and place, which ends maximized.
    assert!(!fits_before_showing(state(false, true, false)));
}

#[test]
fn window_full_screen_is_not_fitted() {
    assert!(!fits_before_showing(state(false, false, true)));
    assert!(!fits_before_showing(state(false, true, true)));
}

#[test]
fn window_minimized_and_given_back_maximized_is_not_fitted() {
    assert!(!fits_before_showing(state(false, true, false)));
}

#[test]
fn window_minimized_or_hidden_and_given_back_restored_is_fitted() {
    assert!(fits_before_showing(state(false, false, false)));
}

#[test]
fn window_looked_at_is_never_fitted() {
    assert!(!fits_before_showing(state(true, false, false)));
    assert!(!fits_before_showing(state(true, true, false)));
    assert!(!fits_before_showing(state(true, false, true)));
}
