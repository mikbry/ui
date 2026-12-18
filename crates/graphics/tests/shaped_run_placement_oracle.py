"""Read the bundled font bytes independently of Rust layout/fixture code.

Run from the repository root: python3 crates/graphics/tests/shaped_run_placement_oracle.py
Standard library only. See shaped_run_placement_oracle.md for the pinned results.
"""
import hashlib, pathlib, struct

def audit(path):
    b = path.read_bytes()
    u16 = lambda o: struct.unpack_from('>H', b, o)[0]
    i16 = lambda o: struct.unpack_from('>h', b, o)[0]
    u32 = lambda o: struct.unpack_from('>I', b, o)[0]
    tables = {b[o:o+4].decode(): u32(o+8) for o in range(12, 12+16*u16(4), 16)}
    cmap = tables['cmap']
    sub = next(cmap+u32(o+4) for o in range(cmap+4,cmap+4+8*u16(cmap+2),8)
               if u16(o)==3 and u16(o+2)==1)
    assert u16(sub)==4
    n = u16(sub+6)//2
    end = sub+14
    start = end+2*n+2
    delta = start+2*n
    ranges = delta+2*n
    def gid(c):
        c=ord(c)
        j=next(j for j in range(n) if u16(end+2*j)>=c)
        assert u16(start+2*j)<=c
        r=u16(ranges+2*j)
        g=u16(ranges+2*j+r+2*(c-u16(start+2*j))) if r else c
        return (g+i16(delta+2*j))%65536 if g else 0
    ids=[gid(c) for c in ['é',' ','e','\u0301']]
    nm=u16(tables['hhea']+34)
    advances=[u16(tables['hmtx']+4*min(g,nm-1)) for g in ids]
    gp=tables['GPOS']
    ll=gp+u16(gp+8)
    lookup=ll+u16(ll+2+4*2)
    assert u16(lookup)==9 and u16(lookup+4)==1
    ext=lookup+u16(lookup+6)
    assert u16(ext)==1 and u16(ext+2)==4
    st=ext+u32(ext+4)
    assert u16(st)==1
    def coverage(o):
        if u16(o)==1:
            return [u16(o+4+2*i) for i in range(u16(o+2))]
        assert u16(o)==2
        result=[]
        for i in range(u16(o+2)):
            rec=o+4+6*i
            assert u16(rec+4)==len(result)
            result.extend(range(u16(rec),u16(rec+2)+1))
        return result
    marks=coverage(st+u16(st+2))
    bases=coverage(st+u16(st+4))
    classes=u16(st+6)
    ma=st+u16(st+8)
    ba=st+u16(st+10)
    rec=ma+2+4*marks.index(ids[3])
    cls=u16(rec)
    def anchor(o):
        assert u16(o)==1
        return [i16(o+2),i16(o+4)]
    mark=anchor(ma+u16(rec+2))
    anchors=[anchor(ba+u16(ba+2+2*(bases.index(g)*classes+cls))) for g in [ids[2],ids[0]]]
    upem=u16(tables['head']+18)
    total=2*advances[0]+advances[2]+3*advances[1]
    print(path.name, hashlib.sha256(b).hexdigest(), 'upem',upem,'ids',ids,'advances',advances,'anchors',anchors,mark,'width units',total,'pixels',total*40/upem)
for p in sorted(pathlib.Path('crates/text/tests/fixtures/lato').glob('*.ttf')):
    audit(p)
