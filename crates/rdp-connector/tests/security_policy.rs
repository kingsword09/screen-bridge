use ironrdp_connector::{ClientConnector, Config, Credentials, DesktopSize, Sequence};
use ironrdp_core::{encode_vec, WriteBuf};
use ironrdp_pdu::{
    gcc::KeyboardType,
    nego::{ConnectionConfirm, ResponseFlags, SecurityProtocol},
    rdp::{
        capability_sets::MajorPlatformType,
        client_info::{CompressionType, PerformanceFlags, TimezoneInfo},
    },
    x224::X224,
};
use screenbridge_rdp_connector::{encode_input, pinned_certificate_decision, RdpInput};
use std::net::SocketAddr;

#[test]
fn advertises_only_credssp_nla_and_forbids_legacy_security() {
    let config = test_config(false, true);
    assert!(!config.enable_tls);
    assert!(config.enable_credssp);
    assert!(!config.enable_standard_rdp_security);

    let mut connector = ClientConnector::new(
        config.clone(),
        "127.0.0.1:50000".parse::<SocketAddr>().unwrap(),
    );
    let mut output = WriteBuf::new();
    assert!(connector
        .initiate_with_security_protocol(SecurityProtocol::SSL, &mut output)
        .is_err());

    let mut connector =
        ClientConnector::new(config, "127.0.0.1:50000".parse::<SocketAddr>().unwrap());
    let mut output = WriteBuf::new();
    connector
        .initiate_with_security_protocol(
            SecurityProtocol::HYBRID | SecurityProtocol::HYBRID_EX,
            &mut output,
        )
        .expect("CredSSP/NLA is enabled");
    assert!(!output.filled().is_empty());
}

#[test]
fn rejects_server_downgrade_to_standard_or_tls_only_protocols() {
    let config = test_config(false, true);
    let mut connector =
        ClientConnector::new(config, "127.0.0.1:50000".parse::<SocketAddr>().unwrap());
    let mut output = WriteBuf::new();
    connector.step(&[], None, &mut output).unwrap();
    assert!(!output.filled().is_empty());

    for protocol in [SecurityProtocol::empty(), SecurityProtocol::SSL] {
        let response = encode_vec(&X224(ConnectionConfirm::Response {
            flags: ResponseFlags::empty(),
            protocol,
        }))
        .unwrap();
        let mut connector = ClientConnector::new(
            test_config(false, true),
            "127.0.0.1:50000".parse::<SocketAddr>().unwrap(),
        );
        connector.step(&[], None, &mut WriteBuf::new()).unwrap();
        assert!(connector
            .step(&response, None, &mut WriteBuf::new())
            .is_err());
    }
}

#[test]
fn default_poc_certificate_policy_rejects_untrusted_certificates() {
    let decision = pinned_certificate_decision("rdp.test:3389".into(), None);
    assert!(!decision(
        b"self-signed test certificate",
        "rdp.test:3389",
        "unknown issuer"
    ));
    let expected = screenbridge_rdp_connector::certificate_sha256(b"self-signed test certificate");
    let pinned = pinned_certificate_decision("rdp.test:3389".into(), Some(expected));
    assert!(pinned(
        b"self-signed test certificate",
        "rdp.test:3389",
        "unknown issuer"
    ));
    assert!(!pinned(
        b"different certificate",
        "rdp.test:3389",
        "unknown issuer"
    ));
    // Reusing a certificate at another host or port must require a new confirmation.
    for endpoint in [
        "other.test:3389",
        "rdp.test:3390",
        "RDP.test:3389",
        "rdp.test:3389@other.test",
    ] {
        assert!(!pinned(
            b"self-signed test certificate",
            endpoint,
            "unknown issuer"
        ));
    }
}

#[test]
fn certificate_confirmation_is_exactly_scoped_to_ipv6_host_port_and_valid_fingerprint() {
    let der = b"same certificate offered at multiple endpoints";
    let hash = screenbridge_rdp_connector::certificate_sha256(der);
    let pinned =
        pinned_certificate_decision("[2001:db8::1]:3389".into(), Some(hash.to_uppercase()));
    assert!(pinned(der, "[2001:db8::1]:3389", "untrusted"));
    assert!(!pinned(der, "[2001:db8::2]:3389", "untrusted"));
    assert!(!pinned(der, "[2001:db8::1]:3390", "untrusted"));
    for malformed in [
        String::new(),
        format!(" {hash}"),
        format!("{hash} "),
        "g".repeat(64),
    ] {
        assert!(!pinned_certificate_decision(
            "host:3389".into(),
            Some(malformed)
        )(der, "host:3389", "untrusted"));
    }
}

#[test]
fn set1_keyboard_and_pointer_events_map_to_ironrdp_fastpath_events() {
    use ironrdp_pdu::input::{
        fast_path::{FastPathInputEvent, KeyboardFlags},
        mouse::PointerFlags,
    };

    let pressed = encode_input(
        RdpInput::Key {
            set1_scancode: 0x1E,
            down: true,
        },
        true,
    )
    .unwrap();
    assert!(
        matches!(pressed.as_slice(), [FastPathInputEvent::KeyboardEvent(flags, 0x1E)] if flags.is_empty())
    );
    let released = encode_input(
        RdpInput::Key {
            set1_scancode: 0xE01D,
            down: false,
        },
        true,
    )
    .unwrap();
    assert!(
        matches!(released.as_slice(), [FastPathInputEvent::KeyboardEvent(flags, 0x1D)] if flags.contains(KeyboardFlags::RELEASE | KeyboardFlags::EXTENDED))
    );
    let mouse = encode_input(
        RdpInput::MouseButton {
            button: 0,
            down: true,
            x: 45,
            y: 90,
        },
        true,
    )
    .unwrap();
    assert!(
        matches!(mouse.as_slice(), [FastPathInputEvent::MouseEvent(event)] if event.flags.contains(PointerFlags::LEFT_BUTTON | PointerFlags::DOWN) && event.x_position == 45 && event.y_position == 90)
    );
}

#[test]
fn refuses_input_when_rdp_server_did_not_negotiate_input_support() {
    assert!(encode_input(RdpInput::MouseMove { x: 1, y: 2 }, false,).is_err());
}

#[allow(deprecated)] // Test values include the compatibility field required by IronRDP's public Config struct.
fn test_config(enable_tls: bool, enable_credssp: bool) -> Config {
    Config {
        desktop_size: DesktopSize {
            width: 1280,
            height: 720,
        },
        monitor_layout: None,
        desktop_scale_factor: 100,
        desktop_physical_size: None,
        desktop_orientation: None,
        device_scale_factor: None,
        monitor_extended_layout: None,
        relative_mouse_input: false,
        enable_tls,
        enable_credssp,
        enable_standard_rdp_security: false,
        credentials: Credentials::UsernamePassword {
            username: "test".into(),
            password: "test".into(),
        },
        domain: None,
        client_build: 2600,
        client_name: "ScreenBridge".into(),
        keyboard_type: KeyboardType::IBM_ENHANCED,
        keyboard_subtype: 0,
        keyboard_functional_keys_count: 12,
        keyboard_layout: 0,
        connection_type: ironrdp_pdu::gcc::ConnectionType::Lan,
        ime_file_name: String::new(),
        bitmap: None,
        dig_product_id: String::new(),
        client_dir: String::new(),
        alternate_shell: String::new(),
        work_dir: String::new(),
        remote_application_mode: false,
        rail_support_level: ironrdp_pdu::rdp::capability_sets::RailSupportLevel::empty(),
        platform: MajorPlatformType::WINDOWS,
        hardware_id: None,
        request_data: None,
        autologon: false,
        enable_audio_playback: false,
        enable_audio_capture: false,
        audio_playback_mode: Some(ironrdp_connector::AudioPlaybackMode::Disabled),
        performance_flags: PerformanceFlags::default(),
        license_cache: None,
        timezone_info: TimezoneInfo::default(),
        compression_type: Some(CompressionType::K64),
        enable_server_pointer: false,
        pointer_software_rendering: false,
        multitransport_flags: None,
        support_dyn_vc_gfx_protocol: false,
        rdp_version: ironrdp_pdu::gcc::RdpVersion::V5_PLUS,
    }
}
