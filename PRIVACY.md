# Local data and network behavior

NEXORA has no analytics or synchronization service. It does not import cookies, passwords or history. Submitted search text goes to Google. A page may contact its own services. WebView2, its updater, certificate and reputation services may use the network under Microsoft and system policy. No promise of zero background traffic.

Default data lives in `%LOCALAPPDATA%\NexoraBrowser\Default`. The web subdirectory belongs to WebView2 and may contain cookies, caches, history, local storage and crash information. The shell saves mode and HTTP(S) locations in session.json. It removes query strings, fragments and URLs containing credentials. Paths can still contain sensitive information. The snapshot is plaintext and does not protect against another process using the same account.

`--qa` creates a fresh temporary directory and attempts cleanup at normal exit. Crashes or locked runtime files can leave remnants. The test-only `--qa=<digits>` mode retains an isolated temporary directory for restart checks. It does not provide incognito guarantees.

To remove data, close the application, allow its runtime processes to exit and remove only the relevant NEXORA profile directory. Removing just session.json resets shell restoration while retaining site data. Do not modify the profile of another browser. The optional hardware script writes a local JSON file and sends nothing. Inspect it before sharing.

## 0.2 shell data
Default, Work and Personal are separate allowlisted profiles. The native menu
opens a new process; an already locked profile is refused. Guest uses a fresh
temporary directory and stores no shell history or bookmarks; the Runtime is
not an incognito guarantee. Clearing shell history/bookmarks filters the fallback
copy too. This is not a secure disk wipe or deletion of cookies, open tabs, or
WebView2's own history. Shell entries contain normalized URL paths (which may
still be sensitive), no query or fragment. Search uses only the explicitly
submitted query and the selected Google, DuckDuckGo or Bing service.
