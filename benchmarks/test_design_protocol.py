import copy
import unittest
from design_protocol import gates

def matrix(n):
    rows=[]
    for i in range(5):
        for k in ('base','candidate'):
            samples=[dict(uss=32*2**20,private_commit=40*2**20,elapsed_ms=j*2000,missing=0) for j in range(3)]
            rows.append(dict(n=n,attempt=i,arm=k,status='OK',clean=True,unchanged=True,state=dict(live=n,discarded=0,protected=n),
            checks=n,switch_ms=([100.]*6 if n>=3 else []),exe_sha256=k,beside_loader_sha256=None,payload_sha256='same',
            client_px=(1000,600),dpi=96,mode='Balanced',steady=copy.deepcopy(samples),panel=samples,cpu_norm=.1))
    return rows

class Regression(unittest.TestCase):
    def test_matched(self):
        for n in (0,1,3,5,10):self.assertEqual(gates(matrix(n),n)['status'],'PASS')
    def test_no_silent_missing(self):
        for mode in ('duplicate','scope','missing','viewport','payload','missing_switch','churn'):
            a=matrix(5)
            if mode=='duplicate':a[1]=a[3]
            if mode=='scope':a[3]['state']['live']-=1
            if mode=='missing':a[1]['steady'][1]['missing']=1
            if mode=='viewport':a[1]['client_px']=(500,500)
            if mode=='payload':a[1]['payload_sha256']='other'
            if mode=='missing_switch':a[1]['switch_ms']=[]
            if mode=='churn':
                a[1]['cpu_norm']=None;self.assertEqual(gates(a,5)['status'],'INCONCLUSIVE');continue
            with self.assertRaises(ValueError):gates(a,5)
    def test_real_gate_violations(self):
        for n,metric in ((0,'uss'),(5,'private_commit'),(10,'p95'),(1,'cpu')):
            a=matrix(n)
            for x in a:
                if x['arm']!='candidate':continue
                if metric in ('uss','private_commit'):
                    for s in x['steady']:s[metric]+=30*2**20
                if metric=='p95':x['switch_ms'][-1]+=200.
                if metric=='cpu':x['cpu_norm']+=2.
            self.assertEqual(gates(a,n)['status'],'FAIL')
if __name__=='__main__':unittest.main()
