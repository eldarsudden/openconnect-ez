# Security policy

## Reporting a vulnerability

Please do not post passwords, private keys, live VPN profiles or exploitable details in public issues. Use the repository's [private vulnerability reporting form](https://github.com/eldarsudden/openconnect-ez/security/advisories/new) if the maintainer has enabled it. If private reporting is unavailable, open an issue asking for a private contact channel without disclosing the vulnerability itself.

Include the GUI/engine versions, operating system, affected component, impact and a minimal reproduction using synthetic credentials. Redact server addresses and authentication output. There is no guaranteed response time or commercial support commitment.

## Current scope

Version 0.3.0 is under development. Linux and Windows ports have not completed native VPN, privilege-elevation or authentication testing. No independent security audit has been completed. Do not treat experimental packages or a passing CI build as security approval for production deployment.

The GUI runs without elevation. A temporary elevated helper validates profiles and starts only the bundled unchanged OpenConnect engine. It has no arbitrary-command API or permanent service. Passwords use the platform credential store; administrator passwords and OTPs are not saved. Secret input is blocked while terminal echo is enabled.

TLS validation is enabled by default against the included CA set. The per-profile Always trust certificate option weakens validation for the configured hostname and should be used only with an understood risk. The bounded in-memory log can contain sensitive server output. Complete erasure of secrets from all memory copies is not guaranteed. A helper or system crash can prevent network cleanup.

## Build and repository practices

- Pin engine sources by SHA-256, check cached downloads too, preserve upstream code and distribute required licenses/sources.
- Pin GitHub Actions by full commit SHA, restrict the token to read-only contents and avoid secrets in pull-request build jobs.
- Review dependency and Action updates; never enable automatic merging of security-sensitive changes without review.
- Do not commit profiles, logs, private/client keys, credentials, signing certificates or local build output.
- Run the publication guard and an independent secret/dependency scan before releases. The publication guard detects only selected patterns and is not a full scanner.

The maintainer must enable GitHub private vulnerability reporting, secret scanning/push protection and dependency alerts in repository settings where available. Files in this repository do not enable those account/repository settings automatically.

The workflow follows the [GitHub Actions secure-use guidance](https://docs.github.com/en/actions/reference/security/secure-use) for action pinning and minimum token permissions.
