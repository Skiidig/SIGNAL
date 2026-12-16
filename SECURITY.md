# Security policy

SIGNAL is a local Windows desktop utility. It does not operate a server, collect telemetry, or require Discord credentials.

## Supported versions

| Version | Supported |
|---|---|
| 0.1.x | Windows x64 source and release candidate |

Windows ARM64 is source-targeted but not runtime-verified. Other platforms are not supported.

## Reporting a vulnerability

Do not open a public issue for a security problem after this repository is published. Use the repository's private GitHub Security Advisory form so the report stays confidential until it is assessed.

This source candidate has not been published. Until a public repository exists, report security issues directly to the project owner through the private channel used to deliver this candidate.

Include the affected version or commit, the Windows version, reproduction steps, and the impact you observed. Do not include Discord tokens, passwords, client secrets, personal activity text, or unrelated files. SIGNAL never needs those secrets.

## Scope

In scope: the SIGNAL executable, installer, local Discord IPC handling, Tauri commands and capabilities, configuration parsing, bridge report handling, process detection, tray lifecycle, and the production frontend.

Out of scope: Discord client vulnerabilities, AMWin-RP, third-party applications, Windows itself, and attacks that require administrator rights or modification of the SIGNAL binary.

The engineering security assessment, threat model and residual risks are in [docs/SECURITY.md](docs/SECURITY.md).
