"""Summarize roadside parcel coverage using an exported city and a paused snapshot."""
import argparse
import json
import math
from collections import Counter, defaultdict
from pathlib import Path


def contains(quad, x, y):
    signs = [(b[0]-a[0])*(y-a[1]) - (b[1]-a[1])*(x-a[0]) for a,b in zip(quad,quad[1:]+quad[:1])]
    return (max(signs)>0 and min(signs)>=0) or (min(signs)<0 and max(signs)<=0)


def samples(control):
    for step in range(1,32):
        t=step/32
        u=1-t
        weights=(u**3,3*u*u*t,3*u*t*t,t**3)
        deriv=(-3*u*u,3*u*u-6*u*t,6*u*t-3*t*t,3*t*t)
        x,y=[sum(w*p[a] for w,p in zip(weights,control)) for a in (0,1)]
        dx,dy=[sum(w*p[a] for w,p in zip(deriv,control)) for a in (0,1)]
        length=math.hypot(dx,dy)
        if length:
            yield x,y,-dy/length,dx/length


def summarize(curves, geometry):
    bins=defaultdict(list)
    for row in geometry:
        quad=row['corners']
        if len(quad)!=4:
            continue
        for_x=[math.floor(p[0]/64) for p in quad]
        for_y=[math.floor(p[1]/64) for p in quad]
        for x in range(min(for_x),max(for_x)+1):
            for y in range(min(for_y),max(for_y)+1):
                bins[x,y].append(row)
    counts=defaultdict(Counter)
    for curve in curves:
        if curve['entryId']!=0xf8900236:
            continue
        for x,y,nx,ny in samples(curve['controls']):
            for offset in (-24,-16,-8,8,16,24):
                px,py=x+offset*nx,y+offset*ny
                hits=[r for r in bins[math.floor(px/64),math.floor(py/64)] if contains(r['corners'],px,py)]
                c=counts[offset]
                c['sampleCount']+=1
                c['hasFrontParcelAndValidParent']+=any(r['flags']&1 and r['parentValid'] for r in hits)
                c['underwaterBlocker']+=any(r['flags']&16 for r in hits)
                c['slopeBlocker']+=any(r['flags']&8 for r in hits)
    return counts

if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('city',type=Path)
    parser.add_argument('snapshot',type=Path)
    args=parser.parse_args()
    print(json.dumps(summarize(json.loads(args.city.read_bytes())['curves'],
                               json.loads(args.snapshot.read_bytes())['geometry']),indent=2))
