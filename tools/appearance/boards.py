"""Synthetic backing windows. Only constant data and the renderer's own study frame."""
from pathlib import Path
from PIL import Image,ImageDraw,ImageFont
import csv,math,numpy as np,cv2 as cv
from functools import lru_cache
import sys
sys.path.insert(0,str(Path(__file__).parent.resolve()))
from matrix import root,cases
cv.setNumThreads(3)
board=root/"board"
types="sheet code art copy screen paper night chart".split()
def index(scene,dpi):return 10*[100,125,150].index(dpi)+types.index(scene)+1
def readraw(p,w,h):return np.fromfile(p,np.uint8).reshape(h,w,4)
def composite(a,b):
    # DXGI stores premultiplied BGRA, not straight alpha.
    return np.minimum(255,a[:,:,:3].astype(np.uint16)+((255-a[:,:,3:]).astype(np.uint16)*b[:,:,:3]+127)//255).astype(np.uint8)
def create(scene,dpi):
    k=dpi/100.;w,h=round(1220*k),round(700*k)
    im=Image.new("RGB",(w,h),"#dadce5")
    d=ImageDraw.Draw(im)
    @lru_cache(maxsize=60)
    def font(n,f="segoeui"):
        return ImageFont.truetype("C:/Windows/Fonts/"+f+".ttf",round(n*k))
    def box(x,y,a,b,c,r=0):
        d.rounded_rectangle(tuple(round(i*k) for i in [x,y,a,b]),radius=round(r*k),fill=c)
    def label(x,y,t,col="#222633",n=17,f="segoeui"):
        d.text((round(x*k),round(y*k)),t,font=font(n,f),fill=col,anchor="lt")
    def title(bg,fg,name):
        box(0,0,1220,43,bg);label(17,12,name,fg,17,"seguisb")
        label(1081,12,"—         □        ×",fg,17)
    if scene in ("sheet","paper"):
        box(0,0,1220,700,"#ffffff");title("#eff2f8","#252f42","Draft report     /     Sample project     •     Read-only")
        box(0,43,196,700,"#f1f3f8")
        for i in range(18):
            label(15,62+36*i,f"{i+1:02}   Note {['A','B','C','D'][i%4]}  /  scene",n=15)
        label(227,65,"Studio checklist",n=32,f="segoeuib")
        if scene=="sheet":
            for i in range(25):
                y=115+23*i
                txt=["Check titles and navigation   ·   Check input alignment   ·   Local sample only.   ",
                     "Preview  #032  /  sliders  24   88   120     Thursday     There are no external services here.      ",
                     "Layout grid  +  crisp small print  //  note before review + export only approved visuals.     "][i%3]
                label(216,y,(txt*2),["#0c1022","#323341","#1c398a"][i%3],16,"consola")
        else:
            label(230,136,"One step at a time",n=22)
            label(230,642,"Local scratchpad · Page 1 of 3",n=15)
    elif scene in ("code","night"):
        box(0,0,1220,700,"#0a0c12");title("#20232b","#e7e9f4","Preview  /  samples.rs     —     Synthetic editor")
        box(0,42,158,700,"#141724")
        label(14,60,"EXPLORER","#d7ddfe",13,"seguisb")
        for i,t in enumerate(["Notes","Canvas","Samples","Fonts","Scenes","Charts","Colors","Tests"]):
            label(13,99+31*i,"›   "+t,"#7988a4",15)
        if scene=="code":
            for i in range(29):
                y=58+i*22
                line=["let mut chart = Plot::new( samples, width, height );   // draw only generated points",
                      "if view.visible() {  chart.draw(grid, Color::Blue, samples.iter());  }",
                      "    let stats = state.readings().iter().collect::<Vec<_>>();   // presentation",
                      "//  warm    dark    ocean      editorial preview        26 : 40     #example",
                      "for (i, segment) in samples.windows(2).enumerate() { axis.attach(i, segment); }"][i%5]
                label(171,y,f"{i+19}      {line}",["#d2dee9","#85dca1","#98bdfd","#adb4c1","#ece9f0"][i%5],17,"consola")
        else:
            label(282,228,"Quiet view","#8c97b5",30)
    elif scene in ("screen","art"):
        # A local application screenshot made from a generated scene, never captured.
        a=np.zeros((h,w,3),np.uint8); yy,xx=np.mgrid[0:h,0:w].astype(np.float32)/k
        for c,(v,e,bump) in enumerate([(39,251,224),(51,195,119),(116,86,-66)]):
            a[:,:,c]=np.clip(v+(e-v)*yy/700+bump*np.exp(-((xx-830)**2+(yy-370)**2)/48000),0,255)
        im=Image.fromarray(a);d=ImageDraw.Draw(im)
        d.ellipse(tuple(round(z*k) for z in (732,157,1014,439)),fill="#fff2b0")
        for i,c in enumerate(["#9c668d","#684679","#344672","#142241"]):
            pts=[(x*k, k*(352+86*i+math.sin(x/84+i*4)*32+math.sin(x/197+i*6)*89+math.cos(x/37+i*3)*11)) for x in range(0,1230,5)]
            d.polygon(pts+[(w,h),(0,h)],fill=c)
        title("#151b2d","#e7ebf8","Gallery     /     Evening · Generated scene")
        label(61,99,"After light","#fdf4ff",58,"segoeuib")
        label(64,188,"Local image preview      /      04","#fcf6ff",19)
        if scene=="screen":
            box(147,201,790,637,"#ffffff",15);box(147,201,790,245,"#eaeff5",15)
            label(170,215,"Assets     •     8 layers",n=17,f="seguisb")
            for j in range(8):
                box(166,265+44*j,775,298+44*j,["#eceff5","#d9e8fc"][j%2],8)
                label(178,274+44*j,f"{j+1:02}        Frame  {j*3+12}     /     Local sample                    On      •      {95-6*j}%",n=16)
            box(903,87,1204,332,"#15182b",14)
            label(923,115,"Components","#eaefff",22,"seguisb")
            for j in range(5):label(924,170+29*j,["Overview","  Panel · colors","  Toolbar · glass","  Heading · type","  Layer · auto"][j],"#e5e9f8")
    elif scene=="chart":
        # Alternating frequency patches. The upper and lower halves have different means.
        a=np.zeros((h,w,3),np.uint8)
        x=np.arange(w)/k
        for j in range(7):
            line=np.where(np.mod(x,2**(j+2))<2**(j+1),244,12).astype(np.uint8)
            a[round(100*k*j):round(100*k*(j+1)),:,:]=line[None,:,None]
        im=Image.fromarray(a);d=ImageDraw.Draw(im)
        title("#131622","#f7f8ff","Contrast chart     /     2 · 4 · 8 · 16 · 32 · 64 · 128 DIP")
    elif scene=="copy":
        # Static copy of the exact same RC4 study app; 001 is never an external file.
        bgra=readraw(root/"before"/"001.bgra",1220,700)
        base=np.full((700,1220,3),242,np.uint8)
        app=composite(bgra,base)
        app=cv.resize(app,(w,h),interpolation=cv.INTER_LINEAR)
        canvas=np.full((h,w,3),(50,49,41),np.uint8)
        dx,dy=round(85*k),round(46*k)
        canvas[dy:,dx:,:]=app[:h-dy,:w-dx,:]
        im=Image.fromarray(canvas[:,:,::-1])
    else: raise ValueError(scene)
    return cv.cvtColor(np.array(im),cv.COLOR_RGB2BGRA)
def main():
    board.mkdir(parents=True,exist_ok=True)
    filters=set()
    for scene in types:
        for dpi in [100,125,150]:
            i=index(scene,dpi)
            px=create(scene,dpi)
            px.tofile(board/f"{i:02}.bgra")
            if dpi==100:cv.imwrite(str(board/f"{scene}.png"),px[:,:,:3])
            # RC4 host is a black box. Use a generous reference Gaussian spread
            # to avoid overstating the before/after improvement. No desktop data.
            for sigma in [2.,20.*dpi/100]:filters.add((i,dpi,round(sigma,3)))
    for row in cases:
        _,route,p,a,b,h,solid,still,d,state,_,scene,__=row
        if a==100 or not b or solid or state in ("fallback","system-contrast","system-solid"):continue
        sigma=max(2.,(2.+28.*(b/100.)**2)*d/100.)
        # Match the composited sigma reported to five decimals by WinRT.
        # 69% / 125% lands on exactly 19.16350, a millipixel tie.
        filters.add((index(scene,d),d,round(round(sigma,5)*1000)/1000))
    (board/"gaussians.tsv").write_text("".join(f"{i}\t{d}\t{v:.3f}\n" for i,d,v in sorted(filters)),"utf-8")
    print("Own surfaces",len(types)*3,"D2D filter cases",len(filters))
if __name__=="__main__":main()
