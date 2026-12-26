"""Only the exact new --qa shell and local, authored synthetic documents. No separate desktop capture."""
from collections import Counter
import re
from pywinauto import Desktop
from native import g, wait
import server
from shield_fixture import fixture
from shield_windows import panel, leave, settled, trial


def collect(app, take):
    # This never accepts an external URL or arbitrary screenshot target.
    assert g.GetClassName(app.h) == 'NexoraFoundation' and app.text(14) == ''
    mode, count = panel(app)
    assert mode == 'Off' and count == 0
    assert 'нет подтверждённой страницы' in app.text(62)
    take('privacy-unknown', 'privacy.no_committed_document')
    leave(app)
    with fixture() as f:
        top = f.pages[0]
        assert re.fullmatch(r'http://127\.0\.0\.1:[0-9]{1,5}', top)
        allow = {top + '/office', top + '/case/basic', top + '/case/except'}
        settled(app, top)
        assert panel(app) == ('Off', 0) and top in app.text(62)
        take('privacy-off', 'site_info.off.confirmed_http_origin', allow)
        app.click(340)
        wait(lambda: 'Shield: Basic' in app.text(62))
        leave(app)
        result = trial(app, f, top, 'basic', True)
        assert result['native_block_delta'] == 2 and f.completions('basic') == 1
        # The test title is set after the DOM output changes. Also require the
        # rendered document's accessibility subtree, not a native tab title alone.
        def exposed_result():
            for doc in Desktop(backend='uia').window(handle=app.h).descendants(control_type='Document'):
                if any(w.window_text() == result['marker'] for w in doc.descendants()):
                    return True
            return False
        wait(exposed_result, 15)
        take('shield-document', 'synthetic_document.basic.network_effect', allow)
        mode, blocked = panel(app)
        assert mode == 'Basic' and blocked == 2 and top in app.text(62)
        take('privacy-basic-blocked', 'privacy.basic.two_observed_blocks', allow)
        app.click(341)
        wait(lambda: 'исключение до выхода' in app.text(62))
        leave(app)
        before = Counter(f.snapshot())
        result = trial(app, f, top, 'except', False)
        assert result['native_block_delta'] == 0 and Counter(f.snapshot()) - before == Counter(documents=1,useful=1,ad=1,tracker=1)
        assert panel(app) == ('Basic', blocked) and 'исключение до выхода' in app.text(62)
        take('privacy-origin-exception', 'privacy.exact_origin_exception_after_requests', allow)
        leave(app)
        srv,base=server.start()
        try:
            target=base+'/file'
            app.go(target)
            denial='Загрузки файлов отключены'
            wait(lambda: denial in g.GetWindowText(app.h) and any(p=='/file' for p,_ in srv.hits),20)
            # DownloadStarting produced a native cancellation notice. This is
            # NOT a saved/verified download or a simulated download manager.
            take('downloads-denied','download.native_denial_after_attachment_response',allow|{target})
            if denial not in g.GetWindowText(app.h):raise ValueError('denial did not persist through capture')
        finally:
            srv.shutdown();srv.server_close()
