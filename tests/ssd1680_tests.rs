#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Test assertions are allowed to panic; the deny-by-default policy in `Cargo.toml`
//! targets library code only. Dual-mode: runs under both `cargo test` (blocking) and
//! `cargo test --no-default-features --features graphics` (async) — see `tests/support/mod.rs`.

use epdsi::prelude::*;

mod support;
use support::*;

#[test]
fn test_ssd1680_gdem0213b74_panel_dimensions() {
    assert_eq!(GDEM0213B74::WIDTH, 122);
    assert_eq!(GDEM0213B74::HEIGHT, 250);
    assert_eq!(GxEPD2_213_B74::WIDTH, 122);
    assert_eq!(GxEPD2_213_B74::HEIGHT, 250);
}

#[test]
fn test_ssd1680_gdey0213b74_panel_matches_gdem_geometry_and_gray4() {
    assert_eq!(GDEY0213B74::WIDTH, GDEM0213B74::WIDTH);
    assert_eq!(GDEY0213B74::HEIGHT, GDEM0213B74::HEIGHT);
    assert_eq!(GxEPD2_213_GDEY0213B74::WIDTH, 122);
    assert_eq!(GxEPD2_213_GDEY0213B74::HEIGHT, 250);
    let gdey = GDEY0213B74::GRAY4.unwrap();
    let gdem = GDEM0213B74::GRAY4.unwrap();
    assert_eq!(gdey.lut, gdem.lut);
    assert_eq!(gdey.vcom, gdem.vcom);
    assert_eq!(gdey.gate_voltage, gdem.gate_voltage);
    assert_eq!(gdey.source_voltage, gdem.source_voltage);
    assert_eq!(gdey.border_waveform, gdem.border_waveform);
    assert_eq!(gdey.lut_end_option, gdem.lut_end_option);
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_init_sequence_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let mut controller = Ssd1680Controller::new(GDEM0213B74::WIDTH, GDEM0213B74::HEIGHT);
    let mut delay = DummyDelay;

    controller
        .init_sequence(&mut bus, &mut delay)
        .await
        .unwrap();
    let records = bus_backend.records.borrow().clone();

    assert_eq!(
        records,
        vec![
            SpiRecord::Command(0x12), // SW_RESET
            SpiRecord::Command(0x01), // DRIVER_CONTROL
            SpiRecord::Data(vec![0xF9, 0x00, 0x00]),
            SpiRecord::Command(0x3C), // BORDER_WAVEFORM_CONTROL
            SpiRecord::Data(vec![0x05]),
            SpiRecord::Command(0x21), // DISPLAY_UPDATE_CTRL1
            SpiRecord::Data(vec![0x00, 0x80]),
            SpiRecord::Command(0x18), // TEMP_CONTROL
            SpiRecord::Data(vec![0x80]),
            SpiRecord::Command(0x11), // DATA_ENTRY_MODE
            SpiRecord::Data(vec![0x03]),
            SpiRecord::Command(0x44),                      // SET_RAMXPOS
            SpiRecord::Data(vec![0x00, 0x0F]),             // (122-1)/8 = 15 = 0x0F
            SpiRecord::Command(0x45),                      // SET_RAMYPOS
            SpiRecord::Data(vec![0x00, 0x00, 0xF9, 0x00]), // 249 = 0xF9
            SpiRecord::Command(0x4E),                      // SET_RAMXCNT
            SpiRecord::Data(vec![0x00]),
            SpiRecord::Command(0x4F), // SET_RAMYCNT
            SpiRecord::Data(vec![0x00, 0x00]),
        ]
    );
}
epd_test!(test_ssd1680_init_sequence, ssd1680_init_sequence_body);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_write_frame_channel_routing_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let mut controller = Ssd1680Controller::new(GDEM0213B74::WIDTH, GDEM0213B74::HEIGHT);

    controller
        .write_frame(&mut bus, ColorChannel::BlackWhite, &[0xAA, 0xBB])
        .await
        .unwrap();
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![SpiRecord::Command(0x24), SpiRecord::Data(vec![0xAA, 0xBB]),]
    );

    bus_backend.records.borrow_mut().clear();
    controller
        .write_frame(&mut bus, ColorChannel::RedYellow, &[0xCC])
        .await
        .unwrap();
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![SpiRecord::Command(0x26), SpiRecord::Data(vec![0xCC])]
    );
}
epd_test!(
    test_ssd1680_write_frame_channel_routing,
    ssd1680_write_frame_channel_routing_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_trigger_refresh_full_and_partial_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let mut delay = DummyDelay;

    // Full mode (default)
    let mut controller = Ssd1680Controller::new(GDEM0213B74::WIDTH, GDEM0213B74::HEIGHT);
    assert_eq!(controller.refresh_mode(), Ssd1680RefreshMode::Full);
    controller
        .trigger_refresh(&mut bus, &mut delay)
        .await
        .unwrap();
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0xE0]),
            SpiRecord::Command(0x20),
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0xF7]),
            SpiRecord::Command(0x20),
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0x83]),
            SpiRecord::Command(0x20),
        ]
    );

    // Partial mode
    bus_backend.records.borrow_mut().clear();
    let mut controller = Ssd1680Controller::new(GDEM0213B74::WIDTH, GDEM0213B74::HEIGHT)
        .with_refresh_mode(Ssd1680RefreshMode::Partial);
    controller
        .trigger_refresh(&mut bus, &mut delay)
        .await
        .unwrap();
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            // Partial-trigger preamble (hard reset has no SPI traffic; only the
            // BORDER_WAVEFORM_CONTROL write that follows it does).
            SpiRecord::Command(0x3C),
            SpiRecord::Data(vec![0x80]),
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0xE0]),
            SpiRecord::Command(0x20),
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0xFF]),
            SpiRecord::Command(0x20),
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0x83]),
            SpiRecord::Command(0x20),
        ]
    );
}
epd_test!(
    test_ssd1680_trigger_refresh_full_and_partial,
    ssd1680_trigger_refresh_full_and_partial_body
);

#[test]
fn test_ssd1680_gdey0266z90_panel_dimensions() {
    assert_eq!(GDEY0266Z90::WIDTH, 152);
    assert_eq!(GDEY0266Z90::HEIGHT, 296);
    assert_eq!(GxEPD2_266c::WIDTH, 152);
    assert_eq!(GxEPD2_266c::HEIGHT, 296);
}

#[test]
fn test_ssd1680_gdey0266t90_panel_dimensions() {
    assert_eq!(GDEY0266T90::WIDTH, 152);
    assert_eq!(GDEY0266T90::HEIGHT, 296);
    assert_eq!(GxEPD2_266_GDEY0266T90::WIDTH, 152);
    assert_eq!(GxEPD2_266_GDEY0266T90::HEIGHT, 296);
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_gdey0266z90_init_sequence_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let mut controller = Ssd1680Controller::new(GDEY0266Z90::WIDTH, GDEY0266Z90::HEIGHT);
    let mut delay = DummyDelay;

    controller
        .init_sequence(&mut bus, &mut delay)
        .await
        .unwrap();
    let records = bus_backend.records.borrow().clone();

    // Same register set and byte values as GxEPD2_266c::_InitDisplay(); only the ordering of the
    // mutually independent 0x3C / 0x21 / 0x18 / 0x11 writes differs.
    assert_eq!(
        records,
        vec![
            SpiRecord::Command(0x12),                // SW_RESET
            SpiRecord::Command(0x01),                // DRIVER_CONTROL
            SpiRecord::Data(vec![0x27, 0x01, 0x00]), // 296-1 = 295 = 0x0127
            SpiRecord::Command(0x3C),                // BORDER_WAVEFORM_CONTROL
            SpiRecord::Data(vec![0x05]),
            SpiRecord::Command(0x21), // DISPLAY_UPDATE_CTRL1
            SpiRecord::Data(vec![0x00, 0x80]),
            SpiRecord::Command(0x18), // TEMP_CONTROL
            SpiRecord::Data(vec![0x80]),
            SpiRecord::Command(0x11), // DATA_ENTRY_MODE
            SpiRecord::Data(vec![0x03]),
            SpiRecord::Command(0x44),                      // SET_RAMXPOS
            SpiRecord::Data(vec![0x00, 0x12]),             // (152-1)/8 = 18 = 0x12
            SpiRecord::Command(0x45),                      // SET_RAMYPOS
            SpiRecord::Data(vec![0x00, 0x00, 0x27, 0x01]), // 295 = 0x0127
            SpiRecord::Command(0x4E),                      // SET_RAMXCNT
            SpiRecord::Data(vec![0x00]),
            SpiRecord::Command(0x4F), // SET_RAMYCNT
            SpiRecord::Data(vec![0x00, 0x00]),
        ]
    );
}
epd_test!(
    test_ssd1680_gdey0266z90_init_sequence,
    ssd1680_gdey0266z90_init_sequence_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_gdey0266t90_init_sequence_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let mut controller = Ssd1680Controller::new(GDEY0266T90::WIDTH, GDEY0266T90::HEIGHT);
    let mut delay = DummyDelay;

    controller
        .init_sequence(&mut bus, &mut delay)
        .await
        .unwrap();
    let records = bus_backend.records.borrow().clone();

    // Same 152x296 dimensions as GDEY0266Z90 on the same default SSD1680 profile, so the byte
    // stream is identical — this panel declares no VCOM/gate-voltage/LUT override either. Pinned
    // directly against the GxEPD2_266_GDEY0266T90 reference driver's _InitDisplay(), which writes
    // the same register set and values (0x3C=0x05, 0x21=[0x00,0x80], 0x18=0x80).
    assert_eq!(
        records,
        vec![
            SpiRecord::Command(0x12),                // SW_RESET
            SpiRecord::Command(0x01),                // DRIVER_CONTROL
            SpiRecord::Data(vec![0x27, 0x01, 0x00]), // 296-1 = 295 = 0x0127
            SpiRecord::Command(0x3C),                // BORDER_WAVEFORM_CONTROL
            SpiRecord::Data(vec![0x05]),
            SpiRecord::Command(0x21), // DISPLAY_UPDATE_CTRL1
            SpiRecord::Data(vec![0x00, 0x80]),
            SpiRecord::Command(0x18), // TEMP_CONTROL
            SpiRecord::Data(vec![0x80]),
            SpiRecord::Command(0x11), // DATA_ENTRY_MODE
            SpiRecord::Data(vec![0x03]),
            SpiRecord::Command(0x44),                      // SET_RAMXPOS
            SpiRecord::Data(vec![0x00, 0x12]),             // (152-1)/8 = 18 = 0x12
            SpiRecord::Command(0x45),                      // SET_RAMYPOS
            SpiRecord::Data(vec![0x00, 0x00, 0x27, 0x01]), // 295 = 0x0127
            SpiRecord::Command(0x4E),                      // SET_RAMXCNT
            SpiRecord::Data(vec![0x00]),
            SpiRecord::Command(0x4F), // SET_RAMYCNT
            SpiRecord::Data(vec![0x00, 0x00]),
        ]
    );
}
epd_test!(
    test_ssd1680_gdey0266t90_init_sequence,
    ssd1680_gdey0266t90_init_sequence_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_gdey0266t90_gray4_init_sequence_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let mut controller =
        Ssd1680Controller::for_panel::<GDEY0266T90>().with_gray4(GDEY0266T90::GRAY4);
    let mut delay = DummyDelay;

    controller
        .init_sequence(&mut bus, &mut delay)
        .await
        .unwrap();
    let records = bus_backend.records.borrow().clone();

    let gray4 = GDEY0266T90::GRAY4.unwrap();
    assert_eq!(gray4.lut.len(), 233);

    // Gray4's analog/waveform block (border/gate/source/lut-end/vcom/LUT) entirely replaces the
    // baseline block (0x3C=0x05, no VCOM/gate/LUT) — everything else (driver control, display
    // update ctrl1, temp control, data entry mode, RAM window/cursor) is unchanged, pinned
    // directly against Adafruit_EPD's `ti_266mfgn_gray4_init_code`.
    assert_eq!(
        records,
        vec![
            SpiRecord::Command(0x12),                // SW_RESET
            SpiRecord::Command(0x01),                // DRIVER_CONTROL
            SpiRecord::Data(vec![0x27, 0x01, 0x00]), // 296-1 = 295 = 0x0127
            SpiRecord::Command(0x3C),                // BORDER_WAVEFORM_CONTROL
            SpiRecord::Data(vec![0x04]),
            SpiRecord::Command(0x03), // GATE_VOLTAGE
            SpiRecord::Data(vec![0x17]),
            SpiRecord::Command(0x04), // SOURCE_VOLTAGE
            SpiRecord::Data(vec![0x41, 0xAE, 0x32]),
            SpiRecord::Command(0x3F), // LUT_END_OPTION
            SpiRecord::Data(vec![0x22]),
            SpiRecord::Command(0x2C), // WRITE_VCOM_REGISTER
            SpiRecord::Data(vec![0x28]),
            SpiRecord::Command(0x32), // WRITE_LUT_REGISTER
            SpiRecord::Data(gray4.lut.to_vec()),
            SpiRecord::Command(0x21), // DISPLAY_UPDATE_CTRL1
            SpiRecord::Data(vec![0x00, 0x80]),
            SpiRecord::Command(0x18), // TEMP_CONTROL
            SpiRecord::Data(vec![0x80]),
            SpiRecord::Command(0x11), // DATA_ENTRY_MODE
            SpiRecord::Data(vec![0x03]),
            SpiRecord::Command(0x44),                      // SET_RAMXPOS
            SpiRecord::Data(vec![0x00, 0x12]),             // (152-1)/8 = 18 = 0x12
            SpiRecord::Command(0x45),                      // SET_RAMYPOS
            SpiRecord::Data(vec![0x00, 0x00, 0x27, 0x01]), // 295 = 0x0127
            SpiRecord::Command(0x4E),                      // SET_RAMXCNT
            SpiRecord::Data(vec![0x00]),
            SpiRecord::Command(0x4F), // SET_RAMYCNT
            SpiRecord::Data(vec![0x00, 0x00]),
        ]
    );
}
epd_test!(
    test_ssd1680_gdey0266t90_gray4_init_sequence,
    ssd1680_gdey0266t90_gray4_init_sequence_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_gdem0213b74_gray4_init_sequence_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let mut controller =
        Ssd1680Controller::for_panel::<GDEM0213B74>().with_gray4(GDEM0213B74::GRAY4);
    let mut delay = DummyDelay;

    controller
        .init_sequence(&mut bus, &mut delay)
        .await
        .unwrap();
    let records = bus_backend.records.borrow().clone();

    let gray4 = GDEM0213B74::GRAY4.unwrap();
    assert_eq!(gray4.lut.len(), 233);
    // Byte-identical to GDEY0266T90's bundle: both come from the same Adafruit reference family
    // for this IC, confirmed by direct comparison against Adafruit's source, not assumed.
    assert_eq!(gray4.lut, GDEY0266T90::GRAY4.unwrap().lut);

    // Same analog/waveform block as GDEY0266T90's Gray4 path (border/gate/source/lut-end/vcom/
    // LUT), pinned directly against Adafruit_EPD's `ti_213mfgn_gray4_init_code`. Only the
    // driver-control/window/cursor bytes differ, reflecting this panel's own 122x250 dimensions.
    assert_eq!(
        records,
        vec![
            SpiRecord::Command(0x12),                // SW_RESET
            SpiRecord::Command(0x01),                 // DRIVER_CONTROL
            SpiRecord::Data(vec![0xF9, 0x00, 0x00]), // 250-1 = 249 = 0x00F9
            SpiRecord::Command(0x3C),                 // BORDER_WAVEFORM_CONTROL
            SpiRecord::Data(vec![0x04]),
            SpiRecord::Command(0x03), // GATE_VOLTAGE
            SpiRecord::Data(vec![0x17]),
            SpiRecord::Command(0x04), // SOURCE_VOLTAGE
            SpiRecord::Data(vec![0x41, 0xAE, 0x32]),
            SpiRecord::Command(0x3F), // LUT_END_OPTION
            SpiRecord::Data(vec![0x22]),
            SpiRecord::Command(0x2C), // WRITE_VCOM_REGISTER
            SpiRecord::Data(vec![0x28]),
            SpiRecord::Command(0x32), // WRITE_LUT_REGISTER
            SpiRecord::Data(gray4.lut.to_vec()),
            SpiRecord::Command(0x21), // DISPLAY_UPDATE_CTRL1
            SpiRecord::Data(vec![0x00, 0x80]),
            SpiRecord::Command(0x18), // TEMP_CONTROL
            SpiRecord::Data(vec![0x80]),
            SpiRecord::Command(0x11), // DATA_ENTRY_MODE
            SpiRecord::Data(vec![0x03]),
            SpiRecord::Command(0x44),          // SET_RAMXPOS
            SpiRecord::Data(vec![0x00, 0x0F]), // (122-1)/8 = 15 = 0x0F
            SpiRecord::Command(0x45),          // SET_RAMYPOS
            SpiRecord::Data(vec![0x00, 0x00, 0xF9, 0x00]), // 249 = 0xF9
            SpiRecord::Command(0x4E),          // SET_RAMXCNT
            SpiRecord::Data(vec![0x00]),
            SpiRecord::Command(0x4F), // SET_RAMYCNT
            SpiRecord::Data(vec![0x00, 0x00]),
        ]
    );
}
epd_test!(
    test_ssd1680_gdem0213b74_gray4_init_sequence,
    ssd1680_gdem0213b74_gray4_init_sequence_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_gdey0266z90_clear_frame_plane_polarity_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let controller = Ssd1680Controller::new(GDEY0266Z90::WIDTH, GDEY0266Z90::HEIGHT);
    let mut driver = EpdBuilder::<_, GDEY0266Z90>::new(controller).build(bus);

    // 152 is byte-aligned: 19 bytes per row x 296 rows.
    let plane_bytes = 152 / 8 * 296;
    assert_eq!(plane_bytes, 5624);

    // The two planes disagree on ink polarity: 0xFF is white in the Black/White plane, but the
    // Red plane is inverted, so 0x00 is *no* red. GxEPD2 and both vendor drivers write ~color.
    for (channel, fill, expected_cmd) in [
        (ColorChannel::BlackWhite, 0xFFu8, 0x24u8),
        (ColorChannel::RedYellow, 0x00u8, 0x26u8),
    ] {
        bus_backend.records.borrow_mut().clear();
        driver.clear_frame(channel, fill).await.unwrap();
        let records = bus_backend.records.borrow().clone();

        assert_eq!(records[0], SpiRecord::Command(expected_cmd));

        // send_data_repeated chunks at 64 bytes, so assert the total rather than one record.
        let written: Vec<u8> = records[1..]
            .iter()
            .flat_map(|record| match record {
                SpiRecord::Data(bytes) => bytes.clone(),
                SpiRecord::Command(byte) => panic!("unexpected command 0x{byte:02X} in frame data"),
            })
            .collect();
        assert_eq!(written.len(), plane_bytes);
        assert!(written.iter().all(|&byte| byte == fill));
    }
}
epd_test!(
    test_ssd1680_gdey0266z90_clear_frame_plane_polarity,
    ssd1680_gdey0266z90_clear_frame_plane_polarity_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_trigger_refresh_fast_full_and_base_map_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let mut delay = DummyDelay;

    // FastFull: Good Display's temperature override (load sensor, force 90 C, reload the OTP LUT)
    // ahead of the 0xC7 display update, all inside the SSD1680 power envelope.
    let mut controller = Ssd1680Controller::new(GDEY0266Z90::WIDTH, GDEY0266Z90::HEIGHT)
        .with_refresh_mode(Ssd168xRefreshMode::FastFull);
    controller
        .trigger_refresh(&mut bus, &mut delay)
        .await
        .unwrap();
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0xB1]), // load temperature from the internal sensor
            SpiRecord::Command(0x20),
            SpiRecord::Command(0x1A),
            SpiRecord::Data(vec![0x5A, 0x00]), // override the register with 90 C
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0x91]), // reload the OTP LUT at that temperature
            SpiRecord::Command(0x20),
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0xE0]),
            SpiRecord::Command(0x20),
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0xC7]),
            SpiRecord::Command(0x20),
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0x83]),
            SpiRecord::Command(0x20),
        ]
    );

    // BaseMap: no preamble, just the 0xF4 base-map load.
    bus_backend.records.borrow_mut().clear();
    let mut controller = Ssd1680Controller::new(GDEY0266Z90::WIDTH, GDEY0266Z90::HEIGHT)
        .with_refresh_mode(Ssd168xRefreshMode::BaseMap);
    controller
        .trigger_refresh(&mut bus, &mut delay)
        .await
        .unwrap();
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0xE0]),
            SpiRecord::Command(0x20),
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0xF4]),
            SpiRecord::Command(0x20),
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0x83]),
            SpiRecord::Command(0x20),
        ]
    );
}
epd_test!(
    test_ssd1680_trigger_refresh_fast_full_and_base_map,
    ssd1680_trigger_refresh_fast_full_and_base_map_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_trigger_refresh_gray4_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let mut delay = DummyDelay;

    // Gray4: 0xC7 fired bare, no temperature preamble, no SSD1680 power envelope — contrast
    // directly against `FastFull`'s 0xE0/.../0x83-wrapped, preamble-preceded sequence above.
    let mut controller = Ssd1680Controller::new(GDEY0266T90::WIDTH, GDEY0266T90::HEIGHT)
        .with_refresh_mode(Ssd168xRefreshMode::Gray4);
    controller
        .trigger_refresh(&mut bus, &mut delay)
        .await
        .unwrap();
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![
            SpiRecord::Command(0x22),
            SpiRecord::Data(vec![0xC7]),
            SpiRecord::Command(0x20),
        ]
    );
}
epd_test!(
    test_ssd1680_trigger_refresh_gray4,
    ssd1680_trigger_refresh_gray4_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_sleep_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let mut controller = Ssd1680Controller::new(GDEM0213B74::WIDTH, GDEM0213B74::HEIGHT);
    let mut delay = DummyDelay;

    controller.sleep(&mut bus, &mut delay).await.unwrap();
    assert_eq!(
        bus_backend.records.borrow().clone(),
        vec![SpiRecord::Command(0x10), SpiRecord::Data(vec![0x01])]
    );
}
epd_test!(test_ssd1680_sleep, ssd1680_sleep_body);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_sleep_has_100ms_settle_delay_body() {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let mut controller = Ssd1680Controller::new(GDEM0213B74::WIDTH, GDEM0213B74::HEIGHT);
    let mut delay = RecordingDelay::new();

    controller.sleep(&mut bus, &mut delay).await.unwrap();
    assert_eq!(delay.calls_ms, vec![100]);
}
epd_test!(
    test_ssd1680_sleep_has_100ms_settle_delay,
    ssd1680_sleep_has_100ms_settle_delay_body
);

// --- `EpdDriver::display_frame` parity with write_frame + refresh (plan item 3b) -------------
//
// One monochrome panel and one Tri-Color panel, both on the shared `Ssd1680Controller`, proving
// `display_frame` emits exactly the same bytes as the two-call sequence it replaces.

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_display_frame_matches_write_then_refresh_mono_body() {
    let frame = [0xAAu8; 122usize.div_ceil(8) * 250];
    let mut delay = DummyDelay;

    let manual_backend = RecordingSpiBus::new();
    let manual_bus =
        SpiBusWrapper::new(&manual_backend, TestDc(&manual_backend), DummyPin, DummyPin);
    let manual_controller = Ssd1680Controller::new(GDEM0213B74::WIDTH, GDEM0213B74::HEIGHT);
    let mut manual_driver = EpdBuilder::<_, GDEM0213B74>::new(manual_controller).build(manual_bus);
    manual_driver
        .write_frame(ColorChannel::BlackWhite, &frame)
        .await
        .unwrap();
    manual_driver.refresh(&mut delay).await.unwrap();

    let combined_backend = RecordingSpiBus::new();
    let combined_bus = SpiBusWrapper::new(
        &combined_backend,
        TestDc(&combined_backend),
        DummyPin,
        DummyPin,
    );
    let combined_controller = Ssd1680Controller::new(GDEM0213B74::WIDTH, GDEM0213B74::HEIGHT);
    let mut combined_driver =
        EpdBuilder::<_, GDEM0213B74>::new(combined_controller).build(combined_bus);
    combined_driver
        .display_frame(ColorChannel::BlackWhite, &frame, &mut delay)
        .await
        .unwrap();

    assert_eq!(
        combined_backend.records.borrow().clone(),
        manual_backend.records.borrow().clone()
    );
}
epd_test!(
    test_ssd1680_display_frame_matches_write_then_refresh_mono,
    ssd1680_display_frame_matches_write_then_refresh_mono_body
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_display_frame_matches_write_then_refresh_tri_color_body() {
    let frame = [0x55u8; 152 / 8 * 296];
    let mut delay = DummyDelay;

    let manual_backend = RecordingSpiBus::new();
    let manual_bus =
        SpiBusWrapper::new(&manual_backend, TestDc(&manual_backend), DummyPin, DummyPin);
    let manual_controller = Ssd1680Controller::new(GDEY0266Z90::WIDTH, GDEY0266Z90::HEIGHT);
    let mut manual_driver = EpdBuilder::<_, GDEY0266Z90>::new(manual_controller).build(manual_bus);
    manual_driver
        .write_frame(ColorChannel::RedYellow, &frame)
        .await
        .unwrap();
    manual_driver.refresh(&mut delay).await.unwrap();

    let combined_backend = RecordingSpiBus::new();
    let combined_bus = SpiBusWrapper::new(
        &combined_backend,
        TestDc(&combined_backend),
        DummyPin,
        DummyPin,
    );
    let combined_controller = Ssd1680Controller::new(GDEY0266Z90::WIDTH, GDEY0266Z90::HEIGHT);
    let mut combined_driver =
        EpdBuilder::<_, GDEY0266Z90>::new(combined_controller).build(combined_bus);
    combined_driver
        .display_frame(ColorChannel::RedYellow, &frame, &mut delay)
        .await
        .unwrap();

    assert_eq!(
        combined_backend.records.borrow().clone(),
        manual_backend.records.borrow().clone()
    );
}
epd_test!(
    test_ssd1680_display_frame_matches_write_then_refresh_tri_color,
    ssd1680_display_frame_matches_write_then_refresh_tri_color_body
);

// --- Characterisation of the init path (plan item 1b) ----------------------------------------
//
// `test_ssd1680_init_sequence` and `test_ssd1680_gdey0266z90_init_sequence` already pin the
// stream byte-for-byte. What was missing is the *absence* assertion: no panel-declared
// configuration reaches the wire today, because the `EpdPanel` hooks are `&self` methods on
// zero-sized types the controller never holds. The LUT upload turns that absence into a
// presence for panels that declare a LUT — and must leave it untouched for those that do not.

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_init_writes_no_lut_or_vcom_today_body() {
    for (width, height) in [
        (GDEM0213B74::WIDTH, GDEM0213B74::HEIGHT),
        (GDEY0266Z90::WIDTH, GDEY0266Z90::HEIGHT),
        (GDEY0266T90::WIDTH, GDEY0266T90::HEIGHT),
    ] {
        let bus_backend = RecordingSpiBus::new();
        let dc = TestDc(&bus_backend);
        let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
        let mut controller = Ssd1680Controller::new(width, height);
        let mut delay = DummyDelay;

        controller
            .init_sequence(&mut bus, &mut delay)
            .await
            .unwrap();

        let records = bus_backend.records.borrow().clone();
        for (command, name) in [
            (0x2Cu8, "VCOM"),
            (0x32, "LUT"),
            (0x03, "gate voltage"),
            (0x04, "source voltage"),
        ] {
            assert!(
                !records.contains(&SpiRecord::Command(command)),
                "{name} register ({command:#04X}) is never written today ({width}x{height})"
            );
        }
    }
}
epd_test!(
    test_ssd1680_init_writes_no_lut_or_vcom_today,
    ssd1680_init_writes_no_lut_or_vcom_today_body
);

// --- Panel config foundation (plan item 2d) --------------------------------------------------

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn record_ssd1680_init(controller: Ssd1680Controller) -> Vec<SpiRecord> {
    let bus_backend = RecordingSpiBus::new();
    let dc = TestDc(&bus_backend);
    let mut bus = SpiBusWrapper::new(&bus_backend, dc, DummyPin, DummyPin);
    let mut controller = controller;
    let mut delay = DummyDelay;
    controller
        .init_sequence(&mut bus, &mut delay)
        .await
        .unwrap();
    let records = bus_backend.records.borrow().clone();
    records
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn ssd1680_for_panel_is_byte_identical_on_both_panels_body() {
    assert_eq!(
        record_ssd1680_init(Ssd1680Controller::for_panel::<GDEM0213B74>()).await,
        record_ssd1680_init(Ssd1680Controller::new(
            GDEM0213B74::WIDTH,
            GDEM0213B74::HEIGHT
        ))
        .await,
    );
    assert_eq!(
        record_ssd1680_init(Ssd1680Controller::for_panel::<GDEY0266Z90>()).await,
        record_ssd1680_init(Ssd1680Controller::new(
            GDEY0266Z90::WIDTH,
            GDEY0266Z90::HEIGHT
        ))
        .await,
    );
    assert_eq!(
        record_ssd1680_init(Ssd1680Controller::for_panel::<GDEY0266T90>()).await,
        record_ssd1680_init(Ssd1680Controller::new(
            GDEY0266T90::WIDTH,
            GDEY0266T90::HEIGHT
        ))
        .await,
    );
}
epd_test!(
    test_ssd1680_for_panel_is_byte_identical_on_both_panels,
    ssd1680_for_panel_is_byte_identical_on_both_panels_body
);

#[test]
fn test_ssd1680_for_panel_carries_the_refresh_mode_builder() {
    // `for_panel` must compose with the builders that already existed, not replace them.
    let controller = Ssd1680Controller::for_panel::<GDEY0266Z90>()
        .with_refresh_mode(Ssd1680RefreshMode::FastFull);
    assert_eq!(controller.refresh_mode(), Ssd1680RefreshMode::FastFull);
    assert_eq!(controller.vcom(), None);
}
