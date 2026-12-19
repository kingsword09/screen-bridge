# Spec Delta

## Purpose

让用户在明确授权后把已登录的 macOS 主显示器作为 RDP 桌面提供给 Windows RDP 客户端，同时隔离 RDP 的认证、权限、网络暴露和生命周期边界。

## ADDED Requirements

### Requirement: RDP host requires explicit local enablement
ScreenBridge SHALL keep the macOS RDP host stopped until a local user explicitly enables it, and SHALL provide a local stop action that immediately ends active sessions.

#### Scenario: Host is disabled by default
- **WHEN** ScreenBridge starts or the RDP host has not been enabled by the local user
- **THEN** no RDP listener or desktop capture SHALL be active

#### Scenario: User stops an active RDP host
- **WHEN** the local user stops RDP hosting
- **THEN** ScreenBridge SHALL close the listener, end the active session, stop capture, and release held remote input

### Requirement: RDP host uses authenticated TLS and NLA only
The macOS RDP host SHALL negotiate TLS with CredSSP/NLA and SHALL reject Standard RDP Security and legacy TLS-only security negotiation.

#### Scenario: Compatible Windows RDP client connects
- **WHEN** a client completes TLS and CredSSP/NLA with the configured RDP credentials
- **THEN** the server SHALL start the authorized desktop session

#### Scenario: Client requests an unsupported security mode
- **WHEN** a client requests Standard RDP Security, TLS-only legacy logon, or omits required NLA
- **THEN** the server SHALL reject the connection before exposing desktop pixels or accepting input

### Requirement: RDP TLS identity is private and reviewable
The RDP host SHALL keep its TLS private key in a user-private location, SHALL expose the certificate SHA-256 fingerprint for client verification, and SHALL NOT write TLS traffic secrets to an ambient key-log file.

#### Scenario: First RDP host startup
- **WHEN** the local user enables RDP hosting for the first time
- **THEN** ScreenBridge SHALL create or provision a server TLS identity with private file permissions and show its certificate fingerprint

#### Scenario: Ambient TLS key logging is configured
- **WHEN** the host process inherits `SSLKEYLOGFILE` or an equivalent ambient key-log setting
- **THEN** the RDP server SHALL continue without writing session traffic secrets to that path

### Requirement: RDP credentials are separate and ephemeral by default
The macOS RDP host SHALL use a dedicated RDP username and password that are separate from ScreenBridge host passwords, PAKE secrets, invitations, and remembered ScreenBridge devices.

#### Scenario: User configures RDP access
- **WHEN** the local user enables RDP hosting
- **THEN** the RDP credentials SHALL be configured through the RDP host flow and SHALL NOT be copied into ScreenBridge PAKE or invitation state

#### Scenario: RDP authentication fails
- **WHEN** a client supplies an incorrect RDP credential
- **THEN** the server SHALL reject it without sending desktop data, accepting input, or logging the credential

### Requirement: RDP listener exposure is bounded
The macOS RDP host SHALL bind to loopback by default and SHALL require explicit local consent before listening on a LAN interface.

#### Scenario: User starts a local-only RDP host
- **WHEN** the user enables hosting without selecting LAN access
- **THEN** the listener SHALL accept connections only through loopback

#### Scenario: User enables LAN access
- **WHEN** the user explicitly selects LAN access and confirms the exposure prompt
- **THEN** the listener SHALL bind only to the selected supported interface and SHALL identify the direct endpoint requirement without claiming ScreenBridge ICE/TURN protection

### Requirement: RDP desktop access follows macOS privacy permissions
The RDP host SHALL require Screen Recording permission before capturing pixels and SHALL require Accessibility and event-posting permission before injecting remote input.

#### Scenario: Required permission is missing
- **WHEN** the user starts an RDP session without the required capture or input permission
- **THEN** ScreenBridge SHALL fail closed with the missing permission identified and SHALL NOT report a controllable desktop session

#### Scenario: Authorized desktop session starts
- **WHEN** NLA succeeds and required macOS permissions are present
- **THEN** ScreenBridge SHALL capture only the selected main desktop for that active RDP session and SHALL deliver only negotiated RDP input

### Requirement: RDP host exposes only the initial desktop capability set
The initial macOS RDP host SHALL support desktop pixels and keyboard/mouse input only; clipboard, audio, drive redirection, RemoteApp, and ScreenBridge-specific controls SHALL remain unsupported.

#### Scenario: Client requests unsupported RDP channels
- **WHEN** an RDP client requests clipboard, audio, drive redirection, or RemoteApp functionality
- **THEN** the server SHALL leave those channels disabled and SHALL NOT expose them as available capabilities

### Requirement: RDP session is bounded to one client and releases resources
The macOS RDP host SHALL serve at most one authenticated client at a time and SHALL release capture and injected input state when that session ends.

#### Scenario: Second client connects during an active session
- **WHEN** another client attempts to connect while an authenticated session is active
- **THEN** the server SHALL reject the new session without replacing or interrupting the active client

#### Scenario: Client disconnects unexpectedly
- **WHEN** the RDP transport closes or the client becomes unresponsive
- **THEN** the server SHALL stop the session capture, release held keys and buttons, and report the disconnected state locally

### Requirement: RDP host reports its protocol boundary
The host UI SHALL identify RDP hosting separately from ScreenBridge v3 hosting and SHALL report the configured bind scope and supported desktop capabilities.

#### Scenario: User reviews RDP host status
- **WHEN** the local user views the host status
- **THEN** the UI SHALL distinguish RDP from ScreenBridge v3 and SHALL show whether hosting is stopped, loopback-only, or LAN-enabled
