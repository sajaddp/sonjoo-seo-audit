# Security Policy

## Supported versions

Security fixes target the latest stable release and the current
[`main` branch](https://github.com/sajaddp/sonjoo-seo-audit/tree/main). See
[GitHub Releases](https://github.com/sajaddp/sonjoo-seo-audit/releases)
for the current release. For an older checkout or CI preview, include the
exact commit and, if practical, check whether the issue still affects `main`.

## Reporting a vulnerability

On the repository's [Security and quality tab](https://github.com/sajaddp/sonjoo-seo-audit/security),
select **Report a vulnerability** to send a private report to the maintainers.
Keep vulnerability details in the private report. Use public issues for
ordinary bugs and feature requests.

Include the Sonjoo version (`sonjoo --version`), commit if known, operating
system, affected component, steps to reproduce, and the security impact. Use
test data and redact credentials, API tokens, and private audit contents.
Coordinate any public disclosure with the maintainers through the report.

## Scope

Sonjoo runs locally. The dashboard and HTTP API are intended for loopback.
API access requires local authentication. The MCP server permits only public
network destinations by default. Security reports can include bypasses of
these boundaries, unauthorized access to saved audit data, or unsafe handling
of fetched pages and other untrusted input.
