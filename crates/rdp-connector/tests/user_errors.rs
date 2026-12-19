use ironrdp_connector::{sspi, ConnectorError, ConnectorErrorKind};
use ironrdp_pdu::nego::FailureCode;
use ironrdp_session::GracefulDisconnectReason;
use screenbridge_rdp_connector::{
    run_session,
    user_error::{
        user_diagnostic, RdpFailure, RdpFailureKind, RdpFailureStage, WindowsHostEdition,
    },
    RdpConfig,
};
use std::{io, sync::Arc};
use tokio::sync::mpsc;
use zeroize::Zeroizing;

#[test]
fn edition_is_reported_only_when_explicitly_known() {
    assert_eq!(
        RdpFailure::known_host_edition(WindowsHostEdition::Home)
            .unwrap()
            .kind,
        RdpFailureKind::UnsupportedHostEdition,
    );
    for edition in [
        WindowsHostEdition::Pro,
        WindowsHostEdition::Enterprise,
        WindowsHostEdition::Server,
        WindowsHostEdition::Unknown,
    ] {
        assert!(RdpFailure::known_host_edition(edition).is_none());
    }
    for kind in [
        io::ErrorKind::TimedOut,
        io::ErrorKind::ConnectionRefused,
        io::ErrorKind::NotFound,
        io::ErrorKind::PermissionDenied,
    ] {
        let error = io::Error::new(kind, "private endpoint/account/password");
        assert_ne!(
            RdpFailure::from_io(RdpFailureStage::TcpConnect, &error).kind,
            RdpFailureKind::UnsupportedHostEdition
        );
    }
}

#[test]
fn transport_failures_do_not_guess_firewall_or_password_causes() {
    for (io_kind, expected) in [
        (
            io::ErrorKind::ConnectionRefused,
            RdpFailureKind::ConnectionRefused,
        ),
        (io::ErrorKind::TimedOut, RdpFailureKind::ConnectionTimedOut),
        (
            io::ErrorKind::AddrNotAvailable,
            RdpFailureKind::NetworkUnavailable,
        ),
    ] {
        let error = io::Error::from(io_kind);
        assert_eq!(
            RdpFailure::from_io(RdpFailureStage::TcpConnect, &error).kind,
            expected
        );
        assert_eq!(
            RdpFailure::from_io(RdpFailureStage::ActiveSession, &error).kind,
            RdpFailureKind::SessionDisconnected
        );
    }
    let timed_out = RdpFailure::new(RdpFailureKind::ConnectionTimedOut).diagnostic();
    assert!(timed_out.detail.contains("不能仅据超时"));
    assert!(timed_out.suggestion.contains("路由/VPN"));
}

#[test]
fn credssp_uses_typed_status_and_does_not_inspect_server_text() {
    for (kind, expected) in [
        (
            sspi::ErrorKind::LogonDenied,
            RdpFailureKind::CredentialsRejected,
        ),
        (
            sspi::ErrorKind::UnknownCredentials,
            RdpFailureKind::CredentialsRejected,
        ),
        (
            sspi::ErrorKind::NoCredentials,
            RdpFailureKind::CredentialsRejected,
        ),
        (
            sspi::ErrorKind::UnsupportedFunction,
            RdpFailureKind::NlaUnsupported,
        ),
        (
            sspi::ErrorKind::SecurityPackageNotFound,
            RdpFailureKind::NlaUnsupported,
        ),
        (
            sspi::ErrorKind::InternalError,
            RdpFailureKind::SecurityNegotiationFailed,
        ),
        (
            sspi::ErrorKind::TimeSkew,
            RdpFailureKind::SecurityNegotiationFailed,
        ),
    ] {
        let error = ConnectorError::new(
            "private account",
            ConnectorErrorKind::Credssp(sspi::Error::new(
                kind,
                "password wrong; Windows Home; sensitive server text",
            )),
        );
        assert_eq!(
            RdpFailure::from_connector(RdpFailureStage::CredSspAuthentication, &error).kind,
            expected
        );
        assert!(
            !RdpFailure::from_connector(RdpFailureStage::CredSspAuthentication, &error)
                .to_string()
                .contains("sensitive")
        );
    }
    let error = ConnectorError::new("private account", ConnectorErrorKind::AccessDenied);
    assert_eq!(
        RdpFailure::from_connector(RdpFailureStage::CredSspAuthentication, &error).kind,
        RdpFailureKind::AccessDenied
    );
    let misleading = ConnectorError::new(
        "private account",
        ConnectorErrorKind::Reason("Windows Home bad password certificate denied".into()),
    );
    assert_eq!(
        RdpFailure::from_connector(RdpFailureStage::SecurityNegotiation, &misleading).kind,
        RdpFailureKind::SecurityNegotiationFailed
    );
}

#[test]
fn negotiation_failure_codes_preserve_security_uncertainty() {
    for (code, expected) in [
        (
            FailureCode::SSL_NOT_ALLOWED_BY_SERVER,
            RdpFailureKind::NlaUnsupported,
        ),
        (
            FailureCode::SSL_CERT_NOT_ON_SERVER,
            RdpFailureKind::SecurityNegotiationFailed,
        ),
        (
            FailureCode::HYBRID_REQUIRED_BY_SERVER,
            RdpFailureKind::SecurityNegotiationFailed,
        ),
        (
            FailureCode::INCONSISTENT_FLAGS,
            RdpFailureKind::SecurityNegotiationFailed,
        ),
    ] {
        let error =
            ConnectorError::new("negotiation", ConnectorErrorKind::Negotiation(code.into()));
        assert_eq!(
            RdpFailure::from_connector(RdpFailureStage::SecurityNegotiation, &error).kind,
            expected
        );
    }
    assert_eq!(
        RdpFailure::tls_failure(true).kind,
        RdpFailureKind::CertificateRejected
    );
    assert_eq!(
        RdpFailure::tls_failure(false).kind,
        RdpFailureKind::TlsHandshakeFailed
    );
}

#[test]
fn context_and_disconnect_diagnostics_never_render_source_identity_or_text() {
    let raw = "alice@private-endpoint:3389; private-secret; private-tenant; cert-data";
    let error = anyhow::anyhow!(raw.to_owned())
        .context(RdpFailure::new(RdpFailureKind::CredentialsRejected))
        .context("developer-only stage");
    let diagnostic = user_diagnostic(&error);
    assert_eq!(diagnostic.code, "rdp_credentials_rejected");
    let text = format!("{diagnostic:?}");
    for private in [
        "alice",
        "private-endpoint",
        "private-secret",
        "private-tenant",
        "cert-data",
    ] {
        assert!(!text.contains(private));
    }
    assert_eq!(
        user_diagnostic(&anyhow::anyhow!(raw.to_owned())).code,
        "rdp_connection_failed"
    );
    let disconnect = RdpFailure::from_disconnect(&GracefulDisconnectReason::Other(raw.to_owned()));
    assert_eq!(disconnect.kind, RdpFailureKind::SessionDisconnected);
    assert!(!disconnect.to_string().contains(raw));
    assert_eq!(
        RdpFailure::from_disconnect(&GracefulDisconnectReason::UserInitiated).kind,
        RdpFailureKind::UserDisconnected
    );
}

#[tokio::test]
async fn actual_refused_tcp_connect_returns_safe_typed_context() {
    // Avoid port 0 (which is an invalid destination) and the usual OS ephemeral range, where
    // another parallel test could reuse a just-closed listener between selection and connect.
    let start = 20_000 + (std::process::id() % 10_000) as u16;
    let port = (0..10_000u16)
        .map(|offset| 20_000 + ((start - 20_000 + offset) % 10_000))
        .find(|port| {
            let Ok(listener) = std::net::TcpListener::bind(("127.0.0.1", *port)) else {
                return false;
            };
            drop(listener);
            matches!(
                std::net::TcpStream::connect(("127.0.0.1", *port)),
                Err(ref error) if error.kind() == std::io::ErrorKind::ConnectionRefused
            )
        })
        .expect("find an unbound, locally refused TCP destination");
    let (_inputs, input_rx) = mpsc::channel(64);
    let (events, mut event_rx) = mpsc::channel(1);
    let error = run_session(
        RdpConfig {
            host: "127.0.0.1".into(),
            port,
            username: "private-account".into(),
            domain: Some("private-domain".into()),
            password: Zeroizing::new("private-password".into()),
            width: 1280,
            height: 720,
        },
        Arc::new(|_, _, _| false),
        input_rx,
        events,
    )
    .await
    .unwrap_err();
    assert_eq!(user_diagnostic(&error).code, "rdp_connection_refused");
    assert!(event_rx.recv().await.is_none());
    let display = error.to_string();
    assert!(!display.contains("127.0.0.1"));
    assert!(!display.contains("private-"));
}

#[tokio::test]
async fn negotiation_stub_reaches_the_real_session_stage_mapping() {
    use ironrdp_core::encode_vec;
    use ironrdp_pdu::{nego::ConnectionConfirm, x224::X224};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut header = [0; 4];
        socket.read_exact(&mut header).await.unwrap();
        let length = usize::from(u16::from_be_bytes([header[2], header[3]]));
        assert!((4..=65535).contains(&length));
        socket.read_exact(&mut vec![0; length - 4]).await.unwrap();
        let rejection = encode_vec(&X224(ConnectionConfirm::Failure {
            code: FailureCode::SSL_NOT_ALLOWED_BY_SERVER,
        }))
        .unwrap();
        socket.write_all(&rejection).await.unwrap();
    });
    let (_input, inputs) = mpsc::channel(64);
    let (events, _event_rx) = mpsc::channel(1);
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        run_session(
            RdpConfig {
                host: "127.0.0.1".into(),
                port,
                username: "private-account".into(),
                domain: None,
                password: Zeroizing::new("private-password".into()),
                width: 1280,
                height: 720,
            },
            Arc::new(|_, _, _| panic!("rejected negotiation must not reach TLS")),
            inputs,
            events,
        ),
    )
    .await
    .unwrap();
    server.await.unwrap();
    assert_eq!(
        user_diagnostic(&result.unwrap_err()).code,
        "rdp_nla_unsupported"
    );
}

#[test]
fn poc_preserves_connector_failure_and_omits_environment_identity() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_rdp-poc"))
        .env("SCREENBRIDGE_RDP_POC_HOST", "127.0.0.1")
        .env("SCREENBRIDGE_RDP_POC_PORT", port.to_string())
        .env("SCREENBRIDGE_RDP_POC_USERNAME", "private-account-marker")
        .env("SCREENBRIDGE_RDP_POC_DOMAIN", "private-domain-marker")
        .env_remove("SCREENBRIDGE_RDP_POC_PASSWORD")
        .env_remove("SCREENBRIDGE_RDP_POC_CERT_SHA256")
        .env_remove("SCREENBRIDGE_RDP_POC_FRAME_OUT")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write as _;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"private-secret-marker")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success());
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.contains("rdp_connection_refused"));
    assert!(text.contains("RDP 端口拒绝了连接"));
    for private in [
        "127.0.0.1",
        "private-account-marker",
        "private-domain-marker",
        "private-secret-marker",
    ] {
        assert!(!text.contains(private));
    }
    assert!(output.stdout.is_empty());
}

#[test]
fn poc_rejects_legacy_password_environment_without_echoing_it() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_rdp-poc"))
        .env(
            "SCREENBRIDGE_RDP_POC_PASSWORD",
            "private-secret-legacy-marker",
        )
        .env_remove("SCREENBRIDGE_RDP_POC_HOST")
        .env_remove("SCREENBRIDGE_RDP_POC_USERNAME")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.contains("rdp_connection_failed"));
    assert!(!text.contains("private-secret-legacy-marker"));
    assert!(output.stdout.is_empty());
}
