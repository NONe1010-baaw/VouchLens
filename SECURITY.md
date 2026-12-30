# Security Policy

VouchLens is a local-first tool:

- It listens only on `127.0.0.1` (control server, default port 11436) and protects it with a random per-launch bearer token stored in `~/Library/Application Support/VouchLens/control.json` (mode 0600).
- It does not collect telemetry or send evidence anywhere. The only network requests are model downloads from the URLs listed in `Resources/model_link.json`, and each file is verified against its expected byte size and SHA-256 before use.
- It does not request microphone, screen-recording or accessibility permissions.

## Reporting a vulnerability

Please open a private security advisory on GitHub (or a minimal issue without exploit details if advisories are unavailable). Include the affected version and steps to reproduce. Do not include personal data from real user evidence in reports.