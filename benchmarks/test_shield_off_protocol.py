"""Strict, pre-declared V0.5 gate tests. No claim of a measured campaign."""
import unittest
from test_design_protocol import matrix
from design_protocol import gates

def cohort(n):
    rows=matrix(n)
    for r in rows:
        r.update(shield_state='OFF' if r['arm']=='candidate' else 'NOT_IMPLEMENTED',
                 runtime_version='159.0.4402.78' if n else None,profile_scope='fresh_guest')
    return rows

class ShieldOffGates(unittest.TestCase):
    def test_equivalent(self):
        for n in (0,1,3,5,10):
            self.assertEqual(gates(cohort(n),n,v05=True)['status'],'PASS')
    def test_unknown_state_or_runtime_never_pass(self):
        for field,value in [('shield_state','ON'),('runtime_version','other'),('profile_scope','persistent')]:
            rows=cohort(5);rows[1][field]=value
            with self.assertRaises(ValueError):gates(rows,5,v05=True)
    def test_tighter_home_regressions(self):
        for metric in ('uss','private_commit','cpu'):
            rows=cohort(0)
            for x in rows:
                if x['arm']!='candidate':continue
                if metric=='cpu':x['cpu_norm']+=.251
                else:
                    for s in x['steady']:s[metric]+=6*2**20
            self.assertEqual(gates(rows,0,v05=True)['status'],'FAIL')
    def test_small_page_commit_gate(self):
        rows=cohort(1)
        for x in rows:
            if x['arm']=='candidate':
                for s in x['steady']:s['private_commit']+=21*2**20
        self.assertEqual(gates(rows,1,v05=True)['status'],'FAIL')
    def test_warm_delay(self):
        rows=cohort(10)
        for x in rows:
            if x['arm']=='candidate':x['switch_ms']=[151.]*6
        self.assertEqual(gates(rows,10,v05=True)['status'],'FAIL')
if __name__=='__main__':unittest.main()
