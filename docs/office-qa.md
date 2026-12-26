# Physical low-end validation

Use an authorized, updated Windows x64 test PC. Do not change corporate policies. Run scripts/Collect-HardwareInfo.ps1 locally. Review the JSON and remove it when finished. Do not publish it. The script does not check entitlement to ESU or a support contract. Confirm those separately.

1. Record system idle, storage type, available RAM, OS and runtime version. Connect no personal accounts. Use a lab loopback server from tests/server.py if authorized. It listens only on 127.0.0.1 port 8765. The product needs no Python installation.
2. Start the portable QA build with --qa. Verify the native start, keyboard navigation, 1366×768 layout, DPI scaling, text input and monitor changes. Inspect the resource dialog and system counters.
3. Switch to Office Lite. Visit /form, enter synthetic Cyrillic text, open /dynamic and one or two static pages. Confirm that pinning prevents sleep. Try explicit sleep on an expendable static page. Check return latency and preserved input on the protected page.
4. Minimize and restore, repeat tab switches and close the app. Stop on sustained paging, poor input responsiveness or low available memory. Do not perform the 100-page stress run on a small machine.
5. Repeat with Balanced and a clean comparison profile if permitted. Label CPU class, RAM, storage, policy and actual active tab counts. Compare time to interact as well as memory. A VM is a separate lab result.

Perform printing only with permission and a benign document. Do not use real portals or credentials. Report failures through sanitized reproduction steps.
