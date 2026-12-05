# Security policy

> ¿Español? Ver [SECURITY.es.md](SECURITY.es.md).

## Supported versions

| Version | Security support |
|---|---|
| Latest beta (`0.3.x-beta.x`, Tauri) | ✅ Receives fixes |
| Older (`0.2.x` and earlier, Electron; `V1.x`) | ❌ Not supported, please upgrade |

## Reporting a vulnerability

**Do not open a public issue** for vulnerabilities. Do not publish tokens, credentials, personal data or proof-of-concept exploits that could put other users at risk.

Use one of these private channels:

1. **GitHub private advisories**: <https://github.com/iDontrixss/KindyrLauncher/security/advisories/new>
2. **Email**: `KindyrSupport@gmail.com` with subject `[SECURITY] short description`

Include: impact, affected version, minimal reproduction steps and known mitigation if any. Do not include third-party data.

## What to expect

- Acknowledgement within ~7 days.
- If confirmed, the fix ships in the next beta with public credit to the reporter (unless anonymity is requested).
- We will never ask for credentials or tokens by email.

## Security model

What the design guarantees and is audited before every release:

- The interface (WebView) never receives Microsoft access tokens.
- Persistent credentials are encrypted (DPAPI on Windows; AES-256-GCM with the system keyring on Linux).
- ZIP contents can never be written outside their destination.
- The window cannot navigate away from the app or open new windows; links open in the system browser. A strict Content Security Policy blocks inline and remote scripts.
- URLs opened or downloaded through Tauri commands are validated in the Rust core. Downloads only come from allowed hosts over HTTPS, with hash checks.
- Updates are only installed if their minisign signature matches the public key embedded in the app.

For your personal data, see the [Privacy Policy](legal/PRIVACY.en.md).
