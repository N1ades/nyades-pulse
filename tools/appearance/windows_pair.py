"""Two inactive HWNDs, private DIBs only. No desktop DC, screen, WGC, capture
or live application. The numerical result tests Win32 source-over, NOT the
visible DWM or a frame taken from Windows. Only our own fixture buffers move."""
from ctypes import wintypes as W
import ctypes as c
from pathlib import Path
import cv2 as cv,numpy as np,sys,json
sys.path.insert(0,str(Path(__file__).parent.resolve()))
from measure import render,host,cases,root
from boards import composite
from contextlib import ExitStack
from struct import pack
cv.setNumThreads(2)
U=c.WinDLL("user32",use_last_error=True)
G=c.WinDLL("gdi32",use_last_error=True)
M=c.WinDLL("msimg32",use_last_error=True)
P=c.c_void_p;I=c.c_int;S=c.c_wchar_p;D=c.c_uint32
class POINT(c.Structure):_fields_=[('x',I),('y',I)]
class BLEND(c.Structure):_fields_=[('op',c.c_ubyte),('flag',c.c_ubyte),('alpha',c.c_ubyte),('format',c.c_ubyte)]
def api(lib,name,rt,*args):
    f=getattr(lib,name)
    f.argtypes=list(args);f.restype=rt
    return f
new=api(U,"CreateWindowExW",P,D,S,S,D,I,I,I,I,P,P,P,P)
free=api(U,"DestroyWindow",I,P)
visible=api(U,"IsWindowVisible",I,P)
layer=api(U,"UpdateLayeredWindow",I,P,P,P,P,P,P,D,P,D)
mem=api(G,"CreateCompatibleDC",P,P)
release=api(G,"DeleteDC",I,P)
bitmap=api(G,"CreateDIBSection",P,P,P,D,P,P,D)
select=api(G,"SelectObject",P,P,P)
delete=api(G,"DeleteObject",I,P)
flush=api(G,"GdiFlush",I)
mix=api(M,"AlphaBlend",I,P,I,I,I,I,P,I,I,I,I,BLEND)
def require(ret):
    if not ret:raise c.WinError(c.get_last_error())
    return ret
def surface(stack,w,h):
    dc=require(mem(None));stack.callback(release,dc)
    header=c.create_string_buffer(pack("<IiiHHIIiiII",40,w,-h,1,32,0,w*h*4,0,0,0,0))
    bits=P()
    bmp=require(bitmap(dc,header,0,c.byref(bits),None,0))
    stack.callback(delete,bmp)
    orig=require(select(dc,bmp));stack.callback(select,dc,orig)
    own=np.ctypeslib.as_array((c.c_ubyte*(w*h*4)).from_address(bits.value)).reshape((h,w,4))
    return dc,own
def hidden(stack,label,w,h):
    # WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOOLWINDOW; WS_POPUP | WS_DISABLED
    win=require(new(0x08080080,"STATIC",label,0x88000000,0,0,w,h,None,None,None,None))
    stack.callback(free,win)
    assert not visible(win)
    return win
def run():
    report=[]
    snapshots=host('after')
    blend=BLEND(0,0,255,1)
    for i in [205,206,219,215]:
        ref=cases[i-1]
        out,ink,fg,plate=render(ref,snapshots[i],"after")
        h,w=out.shape[:2]
        with ExitStack() as stack:
            source=hidden(stack,"Generated scene",w,h)
            pulse=hidden(stack,"Generated Pulse foreground",w,h)
            A,ink_mem=surface(stack,w,h)
            B,scene_mem=surface(stack,w,h)
            O,memory=surface(stack,w,h)
            size=POINT(w,h);zero=POINT(0,0)
            ink_mem[:]=fg
            scene_mem[:,:,:3]=plate
            scene_mem[:,:,3]=255
            require(layer(pulse,None,c.byref(zero),c.byref(size),A,c.byref(zero),0,c.byref(blend),2))
            assert not visible(pulse)
            saved=ink_mem.copy()
            first=None
            for dx,dy in [(0,0),(46,33)]:
                shift=POINT(dx,dy)
                require(layer(source,None,c.byref(shift),c.byref(size),B,c.byref(zero),0,c.byref(blend),2))
                assert not visible(source) and not visible(pulse)
                memory[:]=(32,32,32,255)
                require(mix(O,dx,dy,w-dx,h-dy,B,0,0,w-dx,h-dy,blend))
                require(flush())
                expected=composite(fg,memory)
                require(mix(O,0,0,w,h,A,0,0,w,h,blend))
                require(flush())
                observed=memory[:,:,:3].copy()
                err=np.abs(observed.astype(np.int16)-expected).max()
                assert err<=1 and np.array_equal(saved,ink_mem)
                if first is None:
                    assert np.array_equal(out,expected)
                    first=observed
                else:
                    diff=np.any(first!=observed,axis=2)
                    core=ink[:,:,3]==255
                    assert not diff[core].any()
                    assert diff.sum()>1000
                    report.append(dict(id=i,changed=int(diff.sum()),fixed_ink=int(core.sum()),largest_error=int(err)))
    (root/"paired-native.json").write_text(json.dumps(report,indent=2),"utf8")
    print("Two hidden windows, private BGRA only; moved at 46/33, no DWM capture.",report)
if __name__=="__main__":run()
