# Contributing

Start from an issue or a requirement under specs. Describe the affected user scenario and a reproducible test. Use a feature branch, keep the Cargo lockfile and submit a PR. Direct changes to main, force pushes and release publication are outside the contribution workflow.

Run scripts/Build.ps1 -Verify or the individual checks in docs/build.md. Include synthetic regression coverage. Review the threat model for engine, input, persistence and dependency changes. Match the benchmark method before making performance claims.

Keep credentials, personal URLs, screenshots of real accounts, crash dumps, binaries, profiles and hardware JSON out of Git. Do not paste sensitive data into issues or CI logs. Security reporting guidance is in SECURITY.md.

The owner has not chosen a license. Discuss rights and authorization before contributing third-party material. The owner makes merge and release decisions.
