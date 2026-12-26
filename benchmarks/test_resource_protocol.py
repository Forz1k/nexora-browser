import os
import unittest
from resource_protocol import ARMS, analyze, compact_counts, rotation, safe_sample

class TestQualification(unittest.TestCase):
    def test_schedule(self):
        for i in range(5):
            self.assertEqual(len({rotation(n)[i] for n in range(5)}),5)
    def test_no_private_fields(self):
        s=dict(private_ws=30,private_bytes=10,elapsed=2,read=3,write=4,cpu=0,available=1,system_commit=2,
               commit_limit=3,count=2,missing=0,identities=[['private',1]],url='private',path='private')
        self.assertNotIn('private',str(list(safe_sample(s).values())))
        s['missing']=1
        self.assertIsNone(safe_sample(s)['uss'])
    def test_differing_schema(self):
        self.assertEqual(compact_counts('Контроллеры     5     •     Сон     0',True)['live'],5)
        self.assertIsNone(compact_counts('Контроллеры  5   •   Сон   0',True)['discarded'])
        self.assertEqual(compact_counts('V03 live=3; suspended=0; discarded=2; safe=5; protected=1; warm_limit=2; reclaims=2')['discarded'],2)
        with self.assertRaises(ValueError): compact_counts('no counters')
    def test_incomplete(self):
        with self.assertRaises(ValueError): analyze([],expected_counts=[3])
        with self.assertRaises(ValueError): analyze([dict(n=5,arm=ARMS[0],attempt=0,result='TIMEOUT')])
    def test_paired_recompute_and_guards(self):
        import copy
        import math
        from resource_protocol import SAMPLE_FIELDS
        rows=[]
        for i in range(5):
            for arm in rotation(i):
                lite=arm=='v03_reader_office'
                counters=dict(live=3 if lite else 5,suspended=0,discarded=2 if lite else 0,
                              protected=1,safe=5,warm_limit=2,reclaims=2 if lite else 0)
                samples=[dict.fromkeys(SAMPLE_FIELDS,1) for _ in range(3)]
                for k,s in enumerate(samples):
                    s.update(elapsed_ms=k*2000,missing=0,uss=75 if lite else 100)
                rows.append(dict(n=5,arm=arm,attempt=i,result='OK',painted=5,ready_ms=[1]*5,
                    before_counts=counters,after_counts=counters.copy(),normal_exit_cleanup=True,
                    payload_sha256="b"*64,exe_sha256=("0" if arm=="v02_http" else "1")*64,
                    binary_unchanged=True,cpu_norm=0.25 if lite else 0.1,samples=samples,
                    switches=[dict(was_discarded=False,ms=10)]*6))
        stats=analyze(rows,[5])
        self.assertEqual(stats[-1]['median_paired_pct'],25)
        self.assertTrue(stats[-1]['warm_delay_within_budget'])
        self.assertTrue(stats[-1]['median_memory_goal_observed'])
        self.assertEqual(stats[0]['warm_action_to_paint']['n'],30)
        with self.assertRaises(ValueError):analyze(rows+[rows[0]])
        bad=copy.deepcopy(rows);bad[0]['samples'][1]['uss']=float('nan')
        with self.assertRaises(ValueError):analyze(bad)
        bad=copy.deepcopy(rows);bad[0]['after_counts']['live']=0
        with self.assertRaises(ValueError):analyze(bad)

        bad=copy.deepcopy(rows);bad[0]['payload_sha256']='a'*64
        with self.assertRaises(ValueError):analyze(bad)
        bad=copy.deepcopy(rows);bad[0]['exe_sha256']='b'*64
        with self.assertRaises(ValueError):analyze(bad)
        bad=copy.deepcopy(rows);bad[0]['samples'][1]['elapsed_ms']=0
        with self.assertRaises(ValueError):analyze(bad)
