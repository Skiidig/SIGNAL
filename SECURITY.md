# Security policy

SIGNAL is a local Windows desktop utility. It does not operate a server, collect telemetry, or require Discord credentials.

## Supported versions

| Version | Supported |
|---|---|
| 2.4.x | Windows 11 x64 and ARM64 release builds |

Windows ARM64 release artifacts are built and installer-accepted in CI on a hosted Windows 11 ARM64 runner; physical Snapdragon hardware testing has not been performed. Other platforms are not supported.

## Reporting a vulnerability

Do not open a public issue for a security problem. Use the repository's private GitHub Security Advisory form so the report stays confidential until it is assessed.

Include the affected version or commit, the Windows version, reproduction steps, and the impact you observed. Do not include Discord tokens, passwords, client secrets, personal activity text, or unrelated files. SIGNAL never needs those secrets.

## Scope

In scope: the SIGNAL executable, installer, local Discord IPC handling, built-in or custom Discord Application ID handling, Smart Auto eligibility, Tauri commands and capabilities, configuration parsing, bridge report handling, process detection, tray lifecycle, and the production frontend.

Out of scope: Discord client vulnerabilities, AMWin-RP, third-party applications, Windows itself, and attacks that require administrator rights or modification of the SIGNAL binary.

The engineering security assessment, threat model and residual risks are in [docs/SECURITY.md](docs/SECURITY.md).
