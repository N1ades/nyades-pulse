"""Independent Windows message-pipe/CNG check; no VR APIs or persistent keys."""
import ctypes as c
from ctypes import wintypes as w
import hashlib, json, math, os, struct, subprocess, sys, time, uuid
from pathlib import Path

k = c.WinDLL("kernel32", use_last_error=True)
b = c.WinDLL("bcrypt", use_last_error=True)
V, U, PU, P64 = c.c_void_p, w.DWORD, c.POINTER(w.DWORD), c.POINTER(c.c_int64)
H, BOOL = w.HANDLE, w.BOOL
def bind(d, name, args, ret):
    f = getattr(d, name)
    f.argtypes, f.restype = args, ret
    return f
open_pipe = bind(k,"CreateNamedPipeW",[w.LPCWSTR,U,U,U,U,U,U,V],H)
connect_pipe = bind(k,"ConnectNamedPipe",[H,V],BOOL)
read = bind(k,"ReadFile",[H,V,U,PU,V],BOOL)
write = bind(k,"WriteFile",[H,V,U,PU,V],BOOL)
close = bind(k,"CloseHandle",[H],BOOL)
qpc = bind(k,"QueryPerformanceCounter",[P64],BOOL)
frequency = bind(k,"QueryPerformanceFrequency",[P64],BOOL)
open_ec = bind(b,"BCryptOpenAlgorithmProvider",[c.POINTER(V),w.LPCWSTR,w.LPCWSTR,U],c.c_long)
new_ec = bind(b,"BCryptGenerateKeyPair",[V,c.POINTER(V),U,U],c.c_long)
final_ec = bind(b,"BCryptFinalizeKeyPair",[V,U],c.c_long)
export_ec = bind(b,"BCryptExportKey",[V,V,w.LPCWSTR,V,U,PU,U],c.c_long)
verify_ec = bind(b,"BCryptVerifySignature",[V,V,V,U,V,U,U],c.c_long)
free_ec = bind(b,"BCryptDestroyKey",[V],c.c_long)
close_ec = bind(b,"BCryptCloseAlgorithmProvider",[V,U],c.c_long)
freq = c.c_int64()
assert frequency(c.byref(freq)) and freq.value > 0
def now():
    t = c.c_int64()
    assert qpc(c.byref(t)) and t.value > 0
    return t.value * 1_000_000_000 // freq.value
def get_key():
    alg, key = V(), V()
    assert open_ec(c.byref(alg),"ECDSA_P256",None,0)==0
    assert new_ec(alg,c.byref(key),256,0)==0 and final_ec(key,0)==0
    priv = (c.c_char*104)()
    n = U()
    assert export_ec(key,None,"ECCPRIVATEBLOB",priv,104,c.byref(n),0)==0 and n.value==104
    return alg, key, priv
def recv(h, child):
    deadline=time.monotonic()+2
    buf = (c.c_char*320)()
    n = U()
    while time.monotonic()<deadline:
        if read(h,buf,320,c.byref(n),None):
            assert n.value==320
            return bytes(buf)
        error=c.get_last_error()
        if error==109 or (error==232 and child.poll() is not None):
            return None
        assert error==232, error
        time.sleep(.001)
    raise AssertionError("no packet within 2 s")
def send(h, message):
    n=U()
    assert write(h,message,len(message),c.byref(n),None) and n.value==len(message), c.get_last_error()
def u64(data, at):
    return struct.unpack_from("<Q",data,at)[0]
def check_pkt(data,key,side,kind,seq,nonce):
    assert data is not None and data[:8]==b"NYE2"+bytes((2,kind,side,kind==2))
    assert data[8:40]==nonce and u64(data,40)==seq
    assert [u64(data,j) for j in (56,64,72,80,88,96,248)]==[11,12,13,14,15,16,17]
    digest=hashlib.sha256(data[:256]).digest()
    assert verify_ec(key,None,digest,32,data[256:],64,0)==0
    changed=hashlib.sha256(data[:232]+bytes((data[232]^1,))+data[233:256]).digest()
    assert verify_ec(key,None,changed,32,data[256:],64,0)!=0
    assert 0<=now()-u64(data,48)<100_000_000
    if kind!=2:
        assert data[104:248]==bytes(144)
def case(exe,side,mode,mutation=""):
    name=r"\\.\pipe\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.ind-"+uuid.uuid4().hex
    alg,key,priv=get_key()
    h=open_pipe(name,3,4|2|1|8,1,4096,4096,0,None)
    assert h and h!=V(-1).value, c.get_last_error()
    child=subprocess.Popen([exe,name,str(os.getpid()),"left" if side==1 else "right",mode],
                          stdin=subprocess.PIPE,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE,
                          creationflags=0x08000000)
    try:
        child.stdin.write(priv)
        child.stdin.close()
        c.memset(c.addressof(priv),0,104)
        deadline=time.monotonic()+2
        while not connect_pipe(h,None):
            e=c.get_last_error()
            if e==535: break
            assert e==536 and time.monotonic()<deadline, e
            time.sleep(.001)
        nonce=os.urandom(32)
        send(h,b"NYP2"+bytes((2,side,0,0))+nonce)
        a=recv(h,child)
        check_pkt(a,key,side,1,1,nonce)
        t=now()
        ack=b"NYA2"+bytes((2,1,side,mutation=="reserved"))+nonce+struct.pack("<QQQ",11,t,17)
        if mutation=="nonce":
            ack=ack[:10]+bytes((ack[10]^1,))+ack[11:]
        if mutation=="future":
            ack=ack[:48]+struct.pack("<Q",t+500_000_000)+ack[56:]
        send(h,ack)
        seq=1
        if mode in ("pose-stop","pose-drop") and not mutation:
            last=0
            sign=-1 if side==1 else 1
            for i in range(4):
                seq+=1
                d=recv(h,child)
                check_pkt(d,key,side,2,seq,nonce)
                f,o,lo,hi,arrival=struct.unpack_from("<5Q",d,104)
                assert t<=lo<=hi<=arrival<=f==o<=u64(d,48) and hi-lo==500_000 and o>last
                x,y,z,qx,qy,qz,qw,*anchors=struct.unpack_from("<13d",d,144)
                assert math.isclose(x,sign*(.28+i*.004)) and (y,z)==(1.38,-.16)
                assert qx==0==qz and math.isclose(qy,math.sin(sign*(.06+i*.02)))
                assert math.isclose(qw,math.cos(.06+i*.02))
                assert anchors==[0.,1.64,0.,sign*.4,1.3,-.25]
                last=o
        if not mutation and mode in ("pose-stop","arm-stop"):
            seq+=1
            check_pkt(recv(h,child),key,side,3,seq,nonce)
        assert recv(h,child) is None
        expected=66 if mutation else 0
        assert child.wait(3)==expected,(side,mode,mutation,child.returncode,child.stderr.read())
        return seq
    finally:
        if child.poll() is None:
            child.kill()
            child.wait(2)
        close(h)
        free_ec(key)
        close_ec(alg,0)
if not __debug__:
    raise SystemExit("the witness requires assertions")
if len(sys.argv) != 3:
    raise SystemExit("usage: win_pipe_witness.py <fixture-exe> <expected-sha256>")
exe = str(Path(sys.argv[1]).resolve(strict=True))
if Path(exe).name not in ("pulse-upper-arm-proof.exe", "pulse-upper-arm-proof-frozen.exe"):
    raise SystemExit("unexpected standalone fixture executable name")
if hashlib.sha256(Path(exe).read_bytes()).hexdigest() != sys.argv[2].lower():
    raise SystemExit("fixture executable hash mismatch")
passed=[]
for side in (1,2):
    for mode in ("pose-stop","pose-drop","arm-stop","foreign-epoch"):
        passed.append((side,mode,case(exe,side,mode)))
    for mutation in ("nonce","reserved","future"):
        passed.append((side,mutation,case(exe,side,"pose-stop",mutation)))
print(json.dumps({"scenarios":len(passed),"signed_packets":sum(t[2] for t in passed),"cases":passed}))
