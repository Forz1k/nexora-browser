# Trust boundaries

|Boundary and attacker|Control|Residual risk and evidence needed|
|---|---|---|
|Hostile site → shell, forged IPC, title spoofing|Native address field, untrusted titles restricted to tabs, host objects and messaging off. Reject external schemes, new windows, unsolicited grants and downloads.|A page can imitate chrome inside its rectangle. Inspect redirects, IDNs, fullscreen and keyboard focus.|
|Network → renderer|Evergreen defaults plus certificate cancellation. No UA, OAuth, DRM or proxy workarounds.|An outdated engine or locally trusted root remains a risk. Check actual versions and invalid TLS in QA.|
|Renderer compromise → OS|Preserve vendor sandbox and site isolation. No shell commands, custom protocols or local file navigation.|Vendor vulnerabilities and web file chooser interactions remain. Use disposable profiles only.|
|Local process → session|Separate user directories, exclusive writer, bounded and validated JSON, atomic replacement. No password collection.|Same-account code can read or alter files and override the environment. Paths can be sensitive. No defense against a compromised OS.|
|Contributor or dependency → build|Lockfile, read-only CI, pinned actions, no PR secrets, audit and license review, owner gate.|Review transitive changes, tool downloads and provenance. Hashes alone cannot authenticate a malicious build.|
|Impersonated update → user|No self-updater. Only the platform updates Evergreen. Future releases require signing, verified manifests, rollback protection and a response SLA.|Unsigned QA builds are private. Never bypass Windows warnings.|

V0.2 refuses WebView creation if the launching process supplies a nonempty WEBVIEW2_* variable (including arbitrary fixed runtimes or debugger switches). Native home remains available. Enterprise Runtime policy and a trustworthy Windows installation remain prerequisites; the browser does not disable OS policy.
