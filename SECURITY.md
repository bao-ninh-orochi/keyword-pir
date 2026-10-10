# Security Policy

## Scope and status

This repository is the research artifact for the CSF 2027 paper "Aligning Probes
with Answers: Keyword PIR at the Cost of Index PIR". It has **not** been
independently audited and is not intended for production deployments handling real
user data.

Known, deliberate limitations of the prototype:

- Setup is a trusted, offline, server-side computation; side channels in Setup
  (placement, solvers, hint computation) are out of scope.
- Query, answer and hint objects are in-process Rust values or simple byte
  payloads. There is no transport layer: authentication and transport security are
  out of scope.
- The reference profile is single-threaded and not constant-time hardened beyond
  what is stated in the crate documentation; no audit of the client's key-to-lane
  selection for timing leaks has been done.
- Statistical test seeds are fixed; passing tests are evidence of correctness at
  the tested sizes, not a proof.

## Reporting a vulnerability

Please **do not open a public issue** for security-relevant findings. Use GitHub's
private vulnerability reporting on this repository ("Security" -> "Report a
vulnerability").

## Supported versions

Pre-1.0: only the `main` branch receives fixes. Response and remediation are
best-effort; there is no SLA while the project is a paper artifact.
