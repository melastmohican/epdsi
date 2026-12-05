#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Test assertions are allowed to panic; the deny-by-default policy in `Cargo.toml`
//! targets library code only. Dual-mode: runs under both `cargo test` (blocking) and
//! `cargo test --no-default-features --features graphics` (async) — see `tests/support/mod.rs`.
//!
//! `Jd79667Controller` wraps `Jd7966xController`'s `Jd7966xVariant::Jd79667` arm, which drives
//! `GDEY029F51H`. The byte stream is pinned against Good Display's demo
//! `AU-GDEY029F51H-20230712` (`EPD_init()`, `EPD_sleep()`, `EPD_refresh()`).
//!
//! BUSY is active-low (busy while LOW), so `FixedPin(true)` backs BUSY, as in the JD79661 tests.

use epdsi::prelude::*;

mod support;
use support::*;

#[test]
fn test_jd79667_gdey029f51h_panel_dimensions() {
    assert_eq!(GDEY029F51H::WIDTH, 168);
    assert_eq!(GDEY029F51H::HEIGHT, 384);
    assert_eq!(GDEY029F51H::RAM_WIDTH, 168);
    assert_eq!(GDEY029F51H::COLOR_MODE, ColorMode::QuadColor);
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn jd79667_init_sequence_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Jd79667Controller::new(GDEY029F51H::WIDTH, GDEY029F51H::HEIGHT);
    let mut delay = RecordingDelay::new();

    controller
        .init_sequence(&mut bus, &mut delay)
        .await
        .unwrap();

    // Demo `EPD_init()`: 20 ms wait, then reset with at least 40 ms low and 50 ms high.
    assert_eq!(delay.calls_ms, vec![20, 5, 50, 50]);

    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x4D), // undocumented in the public datasheet, in the demo
            SpiRecord::Data(vec![0x78]),
            SpiRecord::Command(0x00), // PSR, 0F 29 as in the demo
            SpiRecord::Data(vec![0x0F, 0x29]),
            SpiRecord::Command(0x01), // PWR
            SpiRecord::Data(vec![0x07, 0x00]),
            SpiRecord::Command(0x03), // POFS
            SpiRecord::Data(vec![0x10, 0x54, 0x44]),
            SpiRecord::Command(0x06), // BTST_P
            SpiRecord::Data(vec![0x05, 0x00, 0x3F, 0x0A, 0x25, 0x12, 0x1A]),
            SpiRecord::Command(0x50), // CDI
            SpiRecord::Data(vec![0x37]),
            SpiRecord::Command(0x60), // TCON
            SpiRecord::Data(vec![0x02, 0x02]),
            SpiRecord::Command(0x61), // TRES, 168 x 384
            SpiRecord::Data(vec![0x00, 0xA8, 0x01, 0x80]),
            SpiRecord::Command(0xE7),
            SpiRecord::Data(vec![0x1C]),
            SpiRecord::Command(0xE3),
            SpiRecord::Data(vec![0x22]),
            SpiRecord::Command(0xB4),
            SpiRecord::Data(vec![0xD0]),
            SpiRecord::Command(0xB5),
            SpiRecord::Data(vec![0x03]),
            SpiRecord::Command(0xE9),
            SpiRecord::Data(vec![0x01]),
            SpiRecord::Command(0x30), // PLL
            SpiRecord::Data(vec![0x08]),
            SpiRecord::Command(0x04), // POWER_ON, bare
        ]
    );
}
epd_test!(test_jd79667_init_sequence, jd79667_init_sequence_body);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn jd79667_write_frame_pattern_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Jd79667Controller::new(GDEY029F51H::WIDTH, GDEY029F51H::HEIGHT);

    // 168 px * 2 bits / 8 * 384 rows = 16,128 bytes, the vendor `ALLSCREEN_BYTES`.
    controller
        .write_frame_pattern(&mut bus, ColorChannel::BlackWhite, 0x55, 16_128)
        .await
        .unwrap();
    let records = coalesce(&bus_backend.records.borrow());

    assert_eq!(
        records,
        vec![SpiRecord::Command(0x10), SpiRecord::Data(vec![0x55; 16_128])]
    );
}
epd_test!(
    test_jd79667_write_frame_pattern,
    jd79667_write_frame_pattern_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn jd79667_refresh_and_sleep_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, FixedPin(true));
    let mut controller = Jd79667Controller::new(GDEY029F51H::WIDTH, GDEY029F51H::HEIGHT);
    let mut delay = RecordingDelay::new();

    controller
        .trigger_refresh(&mut bus, &mut delay)
        .await
        .unwrap();
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![SpiRecord::Command(0x12), SpiRecord::Data(vec![0x00])]
    );

    bus_backend.records.borrow_mut().clear();
    delay.calls_ms.clear();
    controller.sleep(&mut bus, &mut delay).await.unwrap();
    // Demo `EPD_sleep()`: power off, then "100 ms at least, necessary", then deep sleep. The
    // demo sends `02` without the data byte the datasheet lists (R02H = 00h); we send it.
    assert_eq!(delay.calls_ms, vec![100]);
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x02),
            SpiRecord::Data(vec![0x00]),
            SpiRecord::Command(0x07),
            SpiRecord::Data(vec![0xA5]),
        ]
    );
}
epd_test!(
    test_jd79667_refresh_and_sleep,
    jd79667_refresh_and_sleep_body
);
