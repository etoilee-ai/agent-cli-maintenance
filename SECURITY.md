# Security policy

Report suspected vulnerabilities privately through this repository's GitHub **Security → Report a vulnerability** interface when available. If private reporting is unavailable, open an issue requesting a private contact without exploit details, credentials or personal paths. Do not disclose an unpatched vulnerability in a public issue.

Include the package version (`agent-cli-maintenance --version`), operating system/architecture, installation method and a minimal reproduction using a temporary home. Redact credentials and provider authentication output. A reproduction that uses fake executables is preferred.

The supported maintenance line is the latest released version on the documented platforms. Bootstrap integrity checks, process ownership, target binding and failure recovery are described in [docs/design.md](docs/design.md). Do not bypass an integrity mismatch or replace a pin without reviewing the upstream bytes.
