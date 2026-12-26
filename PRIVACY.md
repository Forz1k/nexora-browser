# Local data and network behavior

NEXORA has no analytics or synchronization service. It does not import cookies, passwords or history. Submitted search text goes to Google. A page may contact its own services. WebView2, its updater, certificate and reputation services may use the network under Microsoft and system policy. No promise of zero background traffic.

Default data lives in `%LOCALAPPDATA%\NexoraBrowser\Default`. The web subdirectory belongs to WebView2 and may contain cookies, caches, history, local storage and crash information. The shell saves mode and HTTP(S) locations in session.json. It removes query strings, fragments and URLs containing credentials. Paths can still contain sensitive information. The snapshot is plaintext and does not protect against another process using the same account.

`--qa` creates a fresh temporary directory and attempts cleanup at normal exit. Crashes or locked runtime files can leave remnants. The test-only `--qa=<digits>` mode retains an isolated temporary directory for restart checks. It does not provide incognito guarantees.

To remove data, close the application, allow its runtime processes to exit and remove only the relevant NEXORA profile directory. Removing just session.json resets shell restoration while retaining site data. Do not modify the profile of another browser. The optional hardware script writes a local JSON file and sends nothing. Inspect it before sharing.
