# NEXORA Engineering Constitution 1.0

1. Preserve the supported engine sandbox, origin isolation, TLS and platform policy. Fail closed if interception is unavailable. Web pages never own the native interface.
2. Keep user state ahead of memory targets. Unknown pages are protected. Never read field contents to classify tabs.
3. Default to local profiles and minimal persistence. No shell telemetry. Use synthetic data for QA. Keep logs, profiles, test results and host details out of Git.
4. Choose the simplest native design that meets the acceptance tests. Require evidence before adding a service, runtime or crate.
5. Measure whole process groups and disclose workload, build, confounders and missing observations. A memory target is a hypothesis.
6. Changes go through reviewed PRs and Windows checks. Only the owner decides licensing, merge, distribution and release. Amend by recording rationale, migration and updated tests in a PR.
