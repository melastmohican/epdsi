#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Test assertions are allowed to panic; the deny-by-default policy in `Cargo.toml`
//! targets library code only. Dual-mode: runs under both `cargo test` (blocking) and
//! `cargo test --no-default-features --features graphics` (async), see `tests/support/mod.rs`.
//!
//! Every expected byte stream below is Good Display's `A32-GDEY075T7-FP4G-20241217` demo, except
//! where a test says the datasheet (UltraChip UC8179c C0.6) was followed instead.
//!
//! BUSY is active-low (busy while LOW), so `FixedPin(true)` backs BUSY.

use epdsi::prelude::*;

mod support;
use support::*;

#[test]
fn test_uc8179_panel_dimensions_and_aliases() {
    assert_eq!(HINK_T075A04::WIDTH, 800);
    assert_eq!(HINK_T075A04::HEIGHT, 480);
    assert_eq!(HINK_T075A04::RAM_WIDTH, 800);
    assert_eq!(HINK_T075A04::COLOR_MODE, ColorMode::BlackWhite);
    // 800 / 8 * 480 = 48,000 bytes: the vendor's EPD_ARRAY.
    assert_eq!(HINK_T075A04::WIDTH / 8 * HINK_T075A04::HEIGHT, 48_000);
    assert_eq!(GDEY075T7::WIDTH, HINK_T075A04::WIDTH);
    assert_eq!(GxEPD2_750_GDEY075T7::HEIGHT, HINK_T075A04::HEIGHT);
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_full_init_sequence_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT);
    let mut delay = RecordingDelay::new();

    controller
        .init_sequence(&mut bus, &mut delay)
        .await
        .unwrap();

    // `EPD_Init`.
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x01),
            SpiRecord::Data(vec![0x07, 0x07, 0x3F, 0x3F]),
            SpiRecord::Command(0x06),
            SpiRecord::Data(vec![0x17, 0x17, 0x28, 0x17]),
            SpiRecord::Command(0x04),
            SpiRecord::Command(0x00),
            SpiRecord::Data(vec![0x1F]),
            SpiRecord::Command(0x61),
            SpiRecord::Data(vec![0x03, 0x20, 0x01, 0xE0]),
            SpiRecord::Command(0x15),
            SpiRecord::Data(vec![0x00]),
            SpiRecord::Command(0x50),
            SpiRecord::Data(vec![0x10, 0x07]),
            SpiRecord::Command(0x60),
            SpiRecord::Data(vec![0x22]),
        ]
    );
    // One reset pulse (5 ms settle, 10 ms low, 10 ms high), then the demo's 100 ms after PON.
    assert_eq!(delay.calls_ms, vec![5, 10, 10, 100]);
}
epd_test!(test_uc8179_full_init_sequence, uc8179_full_init_sequence_body);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_fast_init_sequence_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT)
        .with_refresh_mode(Uc8179RefreshMode::Fast);
    let mut delay = RecordingDelay::new();

    controller
        .init_sequence(&mut bus, &mut delay)
        .await
        .unwrap();

    // `EPD_Init_Fast`: no power setting, no resolution, no TCON.
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x00),
            SpiRecord::Data(vec![0x1F]),
            SpiRecord::Command(0x50),
            SpiRecord::Data(vec![0x10, 0x07]),
            SpiRecord::Command(0x04),
            SpiRecord::Command(0x06),
            SpiRecord::Data(vec![0x27, 0x27, 0x18, 0x17]),
            SpiRecord::Command(0xE0),
            SpiRecord::Data(vec![0x02]),
            SpiRecord::Command(0xE5),
            SpiRecord::Data(vec![0x5A]),
        ]
    );
    assert_eq!(delay.calls_ms, vec![5, 10, 10, 100]);
}
epd_test!(test_uc8179_fast_init_sequence, uc8179_fast_init_sequence_body);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_partial_init_sequence_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT)
        .with_refresh_mode(Uc8179RefreshMode::Partial);
    let mut delay = RecordingDelay::new();

    controller
        .init_sequence(&mut bus, &mut delay)
        .await
        .unwrap();

    // `EPD_Init_Part`.
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x00),
            SpiRecord::Data(vec![0x1F]),
            SpiRecord::Command(0x04),
            SpiRecord::Command(0xE0),
            SpiRecord::Data(vec![0x02]),
            SpiRecord::Command(0xE5),
            SpiRecord::Data(vec![0x6E]),
        ]
    );
}
epd_test!(
    test_uc8179_partial_init_sequence,
    uc8179_partial_init_sequence_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_full_frame_and_refresh_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT);
    let mut delay = RecordingDelay::new();

    // `EPD_WhiteScreen_ALL`: old plane `0x00` on the chip (white), then the new plane, then
    // refresh. Callers pass white-is-1 data and `Full` inverts it, so the old plane is `0xFF`.
    controller
        .write_frame(&mut bus, ColorChannel::RedYellow, &[0xFF, 0xFF])
        .await
        .unwrap();
    controller
        .write_frame(&mut bus, ColorChannel::BlackWhite, &[0xA5, 0x5A])
        .await
        .unwrap();
    controller
        .trigger_refresh(&mut bus, &mut delay)
        .await
        .unwrap();

    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x10),
            SpiRecord::Data(vec![0x00, 0x00]),
            SpiRecord::Command(0x13),
            SpiRecord::Data(vec![0x5A, 0xA5]),
            SpiRecord::Command(0x12),
        ]
    );
    // The demo's necessary 1 ms gap comes first, then the wait for BUSY to assert.
    assert_eq!(delay.calls_ms.first(), Some(&1));
}
epd_test!(
    test_uc8179_full_frame_and_refresh,
    uc8179_full_frame_and_refresh_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_write_frame_pattern_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT);

    // `Full` inverts: a white-is-1 `0xFF` pattern reaches the chip as `0x00`.
    controller
        .write_frame_pattern(&mut bus, ColorChannel::BlackWhite, 0xFF, 48_000)
        .await
        .unwrap();
    let records = coalesce(&bus_backend.records.borrow());

    assert_eq!(
        records,
        vec![SpiRecord::Command(0x13), SpiRecord::Data(vec![0x00; 48_000])]
    );
}
epd_test!(
    test_uc8179_write_frame_pattern,
    uc8179_write_frame_pattern_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_partial_whole_frame_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT)
        .with_refresh_mode(Uc8179RefreshMode::Partial);
    let mut delay = DummyDelay;

    // No window set: `EPD_Dis_PartAll` covers the whole panel.
    controller
        .write_frame(&mut bus, ColorChannel::BlackWhite, &[0x12])
        .await
        .unwrap();
    controller
        .trigger_refresh(&mut bus, &mut delay)
        .await
        .unwrap();

    // CDI `A9 07`, partial in, full window (x 0..=799, y 0..=479, scan `01`), new plane,
    // refresh, partial out (the vendor's `EPD_Dis_Part_Time` ends with `0x92`).
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x50),
            SpiRecord::Data(vec![0xA9, 0x07]),
            SpiRecord::Command(0x91),
            SpiRecord::Command(0x90),
            SpiRecord::Data(vec![0x00, 0x00, 0x03, 0x1F, 0x00, 0x00, 0x01, 0xDF, 0x01]),
            SpiRecord::Command(0x13),
            SpiRecord::Data(vec![0x12]),
            SpiRecord::Command(0x12),
            SpiRecord::Command(0x92),
        ]
    );
}
epd_test!(
    test_uc8179_partial_whole_frame,
    uc8179_partial_whole_frame_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_partial_window_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT)
        .with_refresh_mode(Uc8179RefreshMode::Partial);
    let mut delay = DummyDelay;

    // x 10..=100 rounds to the banks 8..=103, following the datasheet: HRST low three bits are
    // fixed 0 and HRED low three bits fixed 1. y is inclusive.
    controller
        .set_window(&mut bus, 10, 20, 100, 30)
        .await
        .unwrap();
    controller
        .write_frame(&mut bus, ColorChannel::BlackWhite, &[0xAB])
        .await
        .unwrap();
    controller
        .trigger_refresh(&mut bus, &mut delay)
        .await
        .unwrap();

    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x50),
            SpiRecord::Data(vec![0xA9, 0x07]),
            SpiRecord::Command(0x91),
            SpiRecord::Command(0x90),
            SpiRecord::Data(vec![0x00, 0x08, 0x00, 0x67, 0x00, 0x14, 0x00, 0x1E, 0x01]),
            SpiRecord::Command(0x13),
            SpiRecord::Data(vec![0xAB]),
            SpiRecord::Command(0x12),
            SpiRecord::Command(0x92),
        ]
    );
}
epd_test!(test_uc8179_partial_window, uc8179_partial_window_body);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_window_in_full_mode_leaves_partial_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT);
    let mut delay = DummyDelay;

    // Not a vendor sequence: a window outside the `Partial` profile enters partial mode without
    // the `A9 07` CDI and leaves it with partial out after the refresh.
    controller
        .set_window(&mut bus, 0, 0, 7, 7)
        .await
        .unwrap();
    controller
        .write_frame(&mut bus, ColorChannel::BlackWhite, &[0x00])
        .await
        .unwrap();
    controller
        .trigger_refresh(&mut bus, &mut delay)
        .await
        .unwrap();

    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x91),
            SpiRecord::Command(0x90),
            SpiRecord::Data(vec![0x00, 0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0x07, 0x01]),
            SpiRecord::Command(0x13),
            SpiRecord::Data(vec![0xFF]),
            SpiRecord::Command(0x12),
            SpiRecord::Command(0x92),
        ]
    );
}
epd_test!(
    test_uc8179_window_in_full_mode_leaves_partial,
    uc8179_window_in_full_mode_leaves_partial_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_sleep_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT);
    let mut delay = RecordingDelay::new();

    controller.sleep(&mut bus, &mut delay).await.unwrap();

    // `EPD_DeepSleep`: CDI `F7` (one byte), power off, wait, deep sleep with the check code.
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x50),
            SpiRecord::Data(vec![0xF7]),
            SpiRecord::Command(0x02),
            SpiRecord::Command(0x07),
            SpiRecord::Data(vec![0xA5]),
        ]
    );
}
epd_test!(test_uc8179_sleep, uc8179_sleep_body);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_polarity_by_mode_body() {
    // Datasheet CDI table: `DDX` 00 (`10 07`, Full and Fast) makes 1 black, `DDX` 01 (`A9 07`,
    // Partial) makes 1 white. Callers always pass white-is-1, so Full and Fast invert and
    // Partial does not. Bench: an uninverted Full frame drew white on black.
    for (mode, expected) in [
        (Uc8179RefreshMode::Full, 0x0F),
        (Uc8179RefreshMode::Fast, 0x0F),
        (Uc8179RefreshMode::Partial, 0xF0),
    ] {
        let bus_backend = RecordingSpiBus::new();
        let dc = TestDc(&bus_backend);
        let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
        let mut controller = Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT)
            .with_refresh_mode(mode);

        controller
            .write_frame(&mut bus, ColorChannel::RedYellow, &[0xF0])
            .await
            .unwrap();

        let records = bus_backend.records.borrow().clone();
        // Only the bytes after the old-plane command: Partial also sends CDI and window bytes first.
        let plane_start = records
            .iter()
            .position(|r| *r == SpiRecord::Command(0x10))
            .unwrap();
        let data: Vec<u8> = records[plane_start + 1..]
            .iter()
            .filter_map(|r| match r {
                SpiRecord::Data(d) => Some(d.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(data, vec![expected], "{mode:?}");
    }
}
epd_test!(test_uc8179_polarity_by_mode, uc8179_polarity_by_mode_body);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_gray4_init_sequence_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT)
        .with_refresh_mode(Uc8179RefreshMode::Gray4);
    let mut delay = RecordingDelay::new();

    controller
        .init_sequence(&mut bus, &mut delay)
        .await
        .unwrap();

    // `EPD_Init_4G`: the fast init, a 10 ms wait after power on (the fast init waits 100 ms),
    // and `E5 5F`.
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x00),
            SpiRecord::Data(vec![0x1F]),
            SpiRecord::Command(0x50),
            SpiRecord::Data(vec![0x10, 0x07]),
            SpiRecord::Command(0x04),
            SpiRecord::Command(0x06),
            SpiRecord::Data(vec![0x27, 0x27, 0x18, 0x17]),
            SpiRecord::Command(0xE0),
            SpiRecord::Data(vec![0x02]),
            SpiRecord::Command(0xE5),
            SpiRecord::Data(vec![0x5F]),
        ]
    );
    assert_eq!(delay.calls_ms, vec![5, 10, 10, 10]);
}
epd_test!(test_uc8179_gray4_init_sequence, uc8179_gray4_init_sequence_body);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_gray4_planes_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT)
        .with_refresh_mode(Uc8179RefreshMode::Gray4);

    // One byte per plane, eight pixels with the codes White, Light, Dark, Black twice. Epdsi's
    // `Gray4Polarity::ADAFRUIT_SSD1677` raw bits (white is 1): plane A (`BlackWhite`) is 1, 0, 1, 0
    // and plane B (`RedYellow`) is 1, 1, 0, 0. The vendor's `EPD_WhiteScreen_ALL_4G` sends the
    // old plane `0x10` from the low pixel bit and the new plane `0x13` from the high bit, both
    // inverted. So plane A goes to `0x10` and plane B to `0x13`, both inverted again here.
    controller
        .write_frame(&mut bus, ColorChannel::BlackWhite, &[0b1010_1010])
        .await
        .unwrap();
    controller
        .write_frame(&mut bus, ColorChannel::RedYellow, &[0b1100_1100])
        .await
        .unwrap();

    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x10),
            SpiRecord::Data(vec![0b0101_0101]),
            SpiRecord::Command(0x13),
            SpiRecord::Data(vec![0b0011_0011]),
        ]
    );
}
epd_test!(test_uc8179_gray4_planes, uc8179_gray4_planes_body);

/// The data bytes of the first PSR (`0x00`) command in `records`.
fn first_psr(records: &[SpiRecord]) -> Vec<u8> {
    let at = records
        .iter()
        .position(|r| *r == SpiRecord::Command(0x00))
        .expect("no PSR command");
    match &records[at + 1] {
        SpiRecord::Data(d) => d.clone(),
        other => panic!("PSR not followed by data: {other:?}"),
    }
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn uc8179_orientation_psr_body() {
    // Good Display's `EPD_Init_180()` sends PSR `13` where `EPD_Init()` sends `1F`. The other
    // profiles carry the same PSR byte, so the orientation reaches all of them.
    for mode in [
        Uc8179RefreshMode::Full,
        Uc8179RefreshMode::Fast,
        Uc8179RefreshMode::Partial,
        Uc8179RefreshMode::Gray4,
    ] {
        for (orientation, expected) in [
            (Uc8179Orientation::Normal, 0x1F),
            (Uc8179Orientation::Rotate180, 0x13),
        ] {
            let bus_backend = RecordingSpiBus::new();
            let dc = TestDc(&bus_backend);
            let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
            let mut controller =
                Uc8179Controller::new(HINK_T075A04::WIDTH, HINK_T075A04::HEIGHT)
                    .with_refresh_mode(mode)
                    .with_orientation(orientation);
            let mut delay = DummyDelay;

            controller
                .init_sequence(&mut bus, &mut delay)
                .await
                .unwrap();

            let records = bus_backend.records.borrow().clone();
            assert_eq!(first_psr(&records), vec![expected], "{mode:?} {orientation:?}");
        }
    }
}
epd_test!(test_uc8179_orientation_psr, uc8179_orientation_psr_body);
