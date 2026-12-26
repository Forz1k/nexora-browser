import unittest
from protocol import GIB, MIB, PressureStop, check_pressure, delta_cpu, reserve_bytes, summary, validate_plan

class BenchmarkPolicyTest(unittest.TestCase):
    def test_4g(self):
        r = reserve_bytes(4*GIB, 2*GIB, True)
        self.assertGreaterEqual(r, 768*MIB)
        self.assertLess(r, 2*GIB)
        validate_plan(4*GIB, [0,1,3,5,10], True)
        for counts, low in [([1],False),([100],True),([5,1],True)]:
            with self.assertRaises(ValueError): validate_plan(4*GIB, counts, low)
    def test_guard(self):
        check_pressure(2*GIB, GIB, 2*GIB, 4*GIB)
        with self.assertRaises(PressureStop): check_pressure(700*MIB, GIB)
        with self.assertRaises(PressureStop): check_pressure(2*GIB, GIB, 3.8*GIB,4*GIB)
    def test_cpu(self):
        a = dict(missing=0, identities=[[2, 1.0]], cpu=1)
        b = dict(missing=0, identities=[[2, 1.0]], cpu=3)
        self.assertEqual(delta_cpu(a,b,2,4), 25)
        self.assertIsNone(delta_cpu(a,dict(b, identities=[[2,2.0]]),2,4))
        self.assertIsNone(delta_cpu(a,dict(b, missing=1),2,4))
        self.assertIsNone(delta_cpu(a,dict(b, cpu=0),2,4))
    def test_summary(self):
        self.assertEqual(summary([1,2,3,4,5,None])["median"],3)
        self.assertTrue(summary([1])["p95_sparse"])
        self.assertEqual(summary([]),{"n":0})
if __name__ == "__main__": unittest.main()

class LoopbackFixtureTest(unittest.TestCase):
    def test_ready_marker_is_not_a_page_request(self):
        import urllib.request
        import fixture
        s, url = fixture.start()
        try:
            with urllib.request.urlopen(url+"/page1") as r:
                body = r.read().decode()
                self.assertIn("DOMContentLoaded",body)
                self.assertIn("/ready1",body)
            self.assertEqual([p for p,t in s.hits],["/page1"])
            with urllib.request.urlopen(url+"/ready1") as r:
                self.assertEqual(r.status,204)
            self.assertEqual([p for p,t in s.hits],["/page1","/ready1"])
        finally:
            s.shutdown()
            s.server_close()
