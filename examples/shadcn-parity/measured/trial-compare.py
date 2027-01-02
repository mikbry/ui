# compare.py <dump a> <dump b>: every value read of every cell, places from the node's corner
import json,sys
def load(p):
    d={}
    for f in p.split(','):
        for l in open(f):
            r=json.loads(l); k=(r['key'],r['pass'],r['mode']); assert k not in d,k; d[k]=r
    return d
a,b=map(load,sys.argv[1:3]); n=diff=0; worst={}; moved=set(); kinds={}
def walk(x,y,path):
    global n,diff
    if isinstance(x,dict) and isinstance(y,dict) and x.keys()==y.keys(): return [walk(x[k],y[k],path+'.'+k) for k in x]
    if isinstance(x,list) and isinstance(y,list) and len(x)==len(y): return [walk(p,q,path) for p,q in zip(x,y)]
    n+=1
    if x!=y:
        diff+=1; kinds[path]=kinds.get(path,0)+1
        if isinstance(x,(int,float)) and isinstance(y,(int,float)): worst[path]=max(worst.get(path,0),abs(x-y))
        else: worst[path]=f'{x} / {y}'
for k in a.keys()&b.keys():
    for f in ('size','shapes','hits','disabled','focused','pixels'): walk(a[k][f],b[k][f],f)
    if a[k]['at']!=b[k]['at']: moved.add((a[k]['at'][0]-b[k]['at'][0],a[k]['at'][1]-b[k]['at'][1]))
print(f'cells {len(a)} and {len(b)}, in both {len(a.keys()&b.keys())}; values {n}, different {diff}; node moved by {sorted(moved)[:4]}')
for p in kinds: print('  ',p,kinds[p],'largest',worst[p])
