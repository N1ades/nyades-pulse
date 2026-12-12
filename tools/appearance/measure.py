"""Reproducible, offline review. Synthetic D2D backing + the actual PMA app pixels.
No postprocessing of the foreground, no generated labels within the app frame.
"""
from pathlib import Path
from functools import lru_cache
import sys,csv,numpy as np,cv2 as cv, hashlib,re,json
sys.path.insert(0,str(Path(__file__).parent.resolve()))
from matrix import root,cases,palettes
from boards import board,readraw,index,composite
cv.setNumThreads(3)
def sha(b):return hashlib.sha256(b).hexdigest()
def host(phase):
    rows={}
    for line in (root/phase/"host.tsv").read_text().splitlines():
        t=line.split("\t")
        row=[int(v) for v in t[:6]]
        m=re.fullmatch(r"host=(true|false)/([.0-9]+) lens=(true|false)/([.0-9]+) bands=(\d+)/([.0-9]+)(?: sigma=([.0-9]+))?(?: tone=(-?[.0-9]+))?",t[6])
        assert m,t[6]
        visible,k,lens,lk,bands,bk,s,tone=m.groups()
        rows[row[0]]=row[1:]+[visible=="true",float(k),float(lk),int(bands),float(bk),float(s) if s else None,float(tone or 0.)]
        assert lens==visible
    return rows
@lru_cache(maxsize=12)
def loadbench(i,w,h,b):
    path=board/(f"{i:02}"+(f"-{b}" if b else "")+".bgra")
    px=readraw(path,w,h)
    assert np.min(px[:,:,3])>=253,("incorrect fixture",path)
    return px[:,:,:3].copy()
@lru_cache(maxsize=3)
def railmask(w,h,wide):
    scale=w/1220
    x=np.arange(w)/scale+0.5/scale
    y=np.arange(h)[:,None]/scale+0.5/scale
    if wide:
        dx=np.maximum(0,x-220);dy=np.maximum(0,np.abs(y-350)-330)
        return dx*dx+dy*dy<=20*20
    dx=np.maximum(0,np.abs(x-124)-78)
    dy=np.maximum(0,np.abs(y-350)-304)
    return dx*dx+dy*dy<=32*32
def render(ref,data,phase):
    frame,route,p,a,b,hue,solid,still,dpi,state,active,scene,pair=ref
    w,h,alpha,blank,steps,visible,k,lk,bands,bk,sigma,tone=data
    assert (w,h)==(1220*dpi//100,700*dpi//100)
    scale=dpi/100
    i=index(scene,dpi)
    force_solid=solid or state in ("fallback","system-contrast","system-solid")
    assert abs(alpha-(255 if force_solid else a*255/100))<=1
    # Prior RCs turned the host off at zero fill. The new host filters
    # only the backdrop and stays live on a clear surface when requested.
    allowed=(a!=0) if phase=="before" else (b>0)
    assert visible==(not force_solid and a!=100 and allowed), (ref,data)
    if not visible:assert not(k or lk or bk or bands)
    if phase=="after" and visible:
        assert abs(k-(1-(1-b/100)**4))<0.00002
        assert abs(sigma-max(2.0,(2.0+28.0*(b/100)**2)*scale))<0.0001
    base=loadbench(i,w,h,0)
    if visible:
        if phase=="before":sigma=20*scale # reference only: unobservable system-owned material
        diffuse=loadbench(i,w,h,round(sigma*1000))
        plate=cv.addWeighted(base,1-k,diffuse,k,0)
        if lk:
            mask=railmask(w,h,phase=='after')
            plate[mask]=cv.addWeighted(plate,1-lk,diffuse,lk,0)[mask]
        if bk and bands:
            sx=round(3.5)
            layer=loadbench(i,w,h,2000)
            clips=[(0,32,6,668,-sx,0),(233,30,240,670,sx,0),(16,0,210,5,0,-sx),(16,695,210,700,0,sx)] if phase=='after' else [(15,46,28,654,-sx,0),(220,46,233,654,sx,0),(46,15,202,28,0,-sx),(46,672,202,685,0,sx)]
            for x0,y0,x1,y1,dx,dy in clips:
                x,y,l,r=[round(c*scale) for c in (x0,y0,x1,y1)]
                plate[y:r,x:l]=cv.addWeighted(plate[y:r,x:l],1-bk,layer[y-dy:r-dy,x-dx:l-dx],bk,0)
    else:plate=base
    if force_solid or a in (0,100):assert abs(tone)<1e-6
    if tone:
        plate=cv.addWeighted(plate,1-abs(tone),np.zeros_like(plate),0,(255*abs(tone) if tone>0 else 0))
    fg=readraw(root/phase/f"{frame:03}.bgra",w,h)
    ink=readraw(root/phase/f"{frame:03}-ink.bgra",w,h)
    # The unmodified Pulse layer. Empty parts of zero-opacity control faces must
    # have absolutely zero alpha; the whole transparent layer must match ink.
    if phase=="after":
        expected=alpha+(1-alpha/255)*ink[:,:,3].astype(np.float32)
        assert np.max(np.abs(fg[:,:,3].astype(np.float32)-expected))<=1.05, ("unexpected glyph edge",ref)
        if alpha==0:assert np.array_equal(fg[:,:,3],ink[:,:,3])
    out=composite(fg,plate)
    if not force_solid and a==0:
        bare=ink[:,:,3]==0 if phase=="after" else cv.dilate(ink[:,:,3],np.ones((3,3),np.uint8))==0
        assert (fg[bare]==0).all() and (out[bare]==plate[bare]).all()
        if not visible:assert np.array_equal(plate,base)
    if force_solid or a==100:assert np.all(fg[:,:,3]==255)
    return out,ink,fg,plate
srgb=np.arange(256,dtype=np.float32)/255
lut=np.where(srgb<=0.04045,srgb/12.92,((srgb+.055)/1.055)**2.4)
def L(x):
    return .05+.2126*lut[x[...,2]]+.7152*lut[x[...,1]]+.0722*lut[x[...,0]]
def contrast(fg,bg):
    return np.maximum(fg,bg)/np.minimum(fg,bg)
def measures(out,ink,dpi,lines):
    scale=dpi/100
    records=[]
    for n,line in enumerate(lines):
        x,y,w,h,hexcol,label=line.split("\t",5)
        # The historical RC4 baseline deliberately paints a black drop shadow and THEN the
        # exact same watch-face label. Only measure the foreground, not
        # the shadow as if it was a second black label on a dark watch.
        if hexcol=="000000" and n+1<len(lines):
            xx,yy,ww,hh,cc,ll=lines[n+1].split("\t",5)
            if ll==label and w==ww and h==hh and cc!="000000" and 0<float(x)-float(xx)<=1.51 and 0<float(y)-float(yy)<=1.51:continue
        x,y,w,h=[float(v) for v in (x,y,w,h)]
        color=np.array(list(bytes.fromhex(hexcol[-6:]))[::-1],np.uint8)
        x0,y0=max(0,round(x*scale-1)),max(0,round(y*scale-2));x1,y1=round((x+w)*scale+1),round((y+h)*scale+3)
        clip=(slice(y0,y1),slice(x0,x1))
        a=ink[clip]
        if a.size==0:continue
        middle=(a[:,:,3]>185)&(np.max(np.abs(a[:,:,:3].astype(np.int16)-color),axis=2)<10)
        if np.count_nonzero(middle)<6:continue
        # 1 physical pixel beyond the high-coverage part of each glyph. Possible
        # label/line collisions are retained for review; no AA pixels as ink.
        band=cv.dilate(middle.astype(np.uint8),np.ones((3,3),np.uint8)).astype(bool)&(a[:,:,3]<35)
        if band.sum()<5:continue
        values=contrast(L(color),L(out[clip][band]))
        p5,med=np.percentile(values,[5,50])
        records.append([label,round(x,2),round(y,2),round(w,2),round(h,2),hexcol,round(p5,3),round(med,3)])
    return records
def execute(phase,write=True):
    items=host(phase)
    dest=root/("frames-"+phase)
    dest.mkdir(exist_ok=True)
    stats=[]
    seen={}
    surfaces=[]
    for row in cases:
        i,route,theme,alpha,b,hue,solid,still,dpi,state,active,scene,pair=row
        if phase=="before" and pair!="pair":continue
        if phase=="after" and len(items)<len(cases) and i not in items:continue
        assert i in items,(phase,i)
        out,ink,fg,plate=render(row,items[i],phase)
        fingerprint=sha(out.tobytes())
        if fingerprint in seen:print("duplicate",i,seen[fingerprint])
        seen[fingerprint]=i
        labels=(root/phase/f"{i:03}.tsv").read_text("utf-8").splitlines()
        rec=measures(out,ink,dpi,labels)
        for t in rec:stats.append([i,route,theme,alpha,b,dpi,state,scene,*t])
        # Snapshot checksum is over unlabelled BGR pixels for uniqueness.
        key=f"{i:03}-{route}-{state}-{palettes[theme].lower()}-a{alpha:03}-b{b:03}-{dpi}"
        if write:
            ok=cv.imwrite(str(dest/(key+".png")),out,[cv.IMWRITE_PNG_COMPRESSION,2])
            assert ok
        low=[r for r in rec if r[-1]<4.5]
        hi=[r for r in rec if r[-1]<3]
        surfaces.append([*row,key,fingerprint,len(rec),len(low),len(hi),round(np.median([r[-1] for r in rec]),2),sha(fg.tobytes()),sha(ink.tobytes()),items[i][6],(items[i][10] if items[i][5] else 0),round(np.std(cv.Laplacian(cv.cvtColor(plate,cv.COLOR_BGR2GRAY),cv.CV_32F)),4),items[i][11]])
    with (root/f"{phase}-labels.tsv").open("w",encoding="utf-8",newline="") as f:
        csv.writer(f,delimiter="\t",lineterminator="\n").writerows([["id","route","theme","alpha","blur","dpi","state","scene","label","x","y","width","height","colour","p5","median"],*stats])
    with (root/f"{phase}-frames.tsv").open("w",encoding="utf-8",newline="") as f:
        csv.writer(f,delimiter="\t",lineterminator="\n").writerows([["id","route","theme","opacity","blur","hue","solid","still","dpi","state","active","scene","pair","file","rgb_sha","labels","below4.5","below3","median","pmargb_sha","ink_sha","brush_amount","sigma_px","backing_edges","tone"],*surfaces])
    print(phase,"unique",len(seen),"/",len(surfaces),"labels",len(stats),"weak",sum(x[-1]<4.5 for x in stats),"critical",sum(x[-1]<3 for x in stats))
if __name__=="__main__":
    for phase in sys.argv[1:] or ["before","after"]:execute(phase)
