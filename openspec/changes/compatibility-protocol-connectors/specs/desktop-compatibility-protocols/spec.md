# Spec Delta

## Purpose

Let desktop users start Windows RDP and Apple Screen Sharing sessions from ScreenBridge while keeping each protocol's host prerequisites, authentication, security, capabilities, and network limits visible and distinct from ScreenBridge v3.

## ADDED Requirements

### Requirement: Protocol selection is separate from network path selection
ScreenBridge SHALL let desktop users select ScreenBridge, Windows RDP, or Apple Screen Sharing as a protocol independently of any network path policy, and SHALL NOT silently switch protocols when a route is unavailable.

#### Scenario: User selects a compatibility protocol
- **WHEN** the user chooses Windows RDP or Apple Screen Sharing in the desktop connection flow
- **THEN** ScreenBridge SHALL open that connector and SHALL keep the chosen protocol visible through the connection and active session

#### Scenario: Selected route is unsupported by a compatibility connector
- **WHEN** the user requests the self-hosted ICE/TURN path for RDP or Apple Screen Sharing and that connector has no participating remote gateway
- **THEN** ScreenBridge SHALL report that the requested route is unsupported and SHALL NOT fall back to ScreenBridge v3 or another protocol

### Requirement: Windows RDP connections use the existing Windows Remote Desktop service
The RDP connector SHALL connect to a user-selected Windows endpoint that already exposes Remote Desktop, SHALL use the host's supported authentication and encryption negotiation, and SHALL report unsupported host editions, disabled services, and authentication failures without claiming ScreenBridge host features.

#### Scenario: Windows RDP endpoint accepts the connection
- **WHEN** the endpoint is reachable, Remote Desktop is enabled, and the user supplies valid credentials
- **THEN** ScreenBridge SHALL show the remote desktop and allow only the input and display operations negotiated by the RDP connector

#### Scenario: Windows endpoint cannot host RDP
- **WHEN** the endpoint refuses RDP, has Remote Desktop disabled, or runs an edition that cannot accept incoming RDP sessions
- **THEN** ScreenBridge SHALL show a protocol-specific explanation and SHALL NOT attempt ScreenBridge authentication as a fallback

### Requirement: Apple Screen Sharing connections use an explicitly supported Apple service security mode
The Apple connector SHALL identify the target as the built-in macOS Screen Sharing service, SHALL distinguish supported Apple authentication/security types from generic VNC, and SHALL NOT accept an authentication mode that leaves remote credentials or session input exposed contrary to the connector's declared security policy.

#### Scenario: Apple Screen Sharing offers a supported secure mode
- **WHEN** the target offers an Apple security mode supported by the connector and the user is authorized to access that Mac
- **THEN** ScreenBridge SHALL authenticate with the target and display the negotiated security mode in the session details

#### Scenario: Target only offers an unsupported or insecure VNC mode
- **WHEN** the target offers only a VNC mode whose credential or session traffic does not meet the connector's security policy
- **THEN** ScreenBridge SHALL fail closed with setup guidance and SHALL NOT silently downgrade to that mode

### Requirement: Compatibility sessions expose only connector-supported controls
The desktop session UI SHALL derive video, input, audio, clipboard, multi-display, and reconnect controls from the selected connector's reported capabilities.

#### Scenario: Connector lacks a ScreenBridge session feature
- **WHEN** an RDP or Apple Screen Sharing session does not negotiate a feature such as file transfer or ScreenBridge privacy controls
- **THEN** ScreenBridge SHALL hide or disable that feature and SHALL explain the limitation when the user invokes a related action

### Requirement: Compatibility credentials are isolated from ScreenBridge credentials
RDP usernames/passwords and Apple account credentials SHALL be collected for the selected connector, SHALL NOT be sent through ScreenBridge PAKE, and SHALL NOT be stored or written to logs unless the user explicitly opts into an approved operating-system credential store.

#### Scenario: User connects with compatibility credentials
- **WHEN** the user enters credentials for RDP or Apple Screen Sharing
- **THEN** ScreenBridge SHALL pass them only to that connector's authentication flow and SHALL omit them from logs, diagnostics, and ScreenBridge password configuration

#### Scenario: User declines credential storage
- **WHEN** the user completes a compatibility connection without opting into credential storage
- **THEN** ScreenBridge SHALL discard the credentials when the connection and its pending retries end
