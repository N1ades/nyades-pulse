"""Minimal, bounded read-only MAT v5 parser for the exact published schema.
No executable MATLAB, pickle, object instantiation, or general format fallback.
"""
import math
import struct
import zlib
import numpy as np
WANTED=set(tuple(x.split('.')) for x in [
  'Marker.RFHD','Marker.RBHD','Marker.LFHD','Marker.LBHD',
  'Marker.RELBL','Marker.RELBM','Marker.LELBL','Marker.LELBM',
  'Marker.RWRA','Marker.RWRB','Marker.LWRA','Marker.LWRB',
  'IMU.RHA.IMUPos','IMU.LHA.IMUPos','IMU.RHA.IMURot','IMU.LHA.IMURot',
  'IMU.RHA.Marker1','IMU.RHA.Marker2','IMU.RHA.Marker3',
  'IMU.LHA.Marker1','IMU.LHA.Marker2','IMU.LHA.Marker3',
  'IMU.RFA.Acc','IMU.LFA.Acc','IMU.RFA.Gyro','IMU.LFA.Gyro',
  'Segment.RUA.ProxEndPos','Segment.LUA.ProxEndPos',
])
TIME={('time',),('Time',),('t',),('TimeStamp',)}
MI_DT={1:'i1',2:'u1',3:'<i2',4:'<u2',5:'<i4',6:'<u4',7:'<f4',9:'<f8',12:'<i8',13:'<u8'}
def tag(b,at):
    if at+8>len(b): raise ValueError(f'Truncated MAT element at {at}')
    a,n=struct.unpack_from('<II',b,at)
    if a>>16:
        kind,length=a&65535,a>>16
        if not (1<=length<=4 and kind in MI_DT): raise ValueError('invalid small data type')
        return kind,b[at+4:at+4+length],at+8
    if n > len(b)-(at+8): raise ValueError('MAT length exceeds container')
    end=at+8+n
    # MATLAB does not pad compressed top-level elements.
    return a,b[at+8:end],end if a==15 else ((end+7)&~7)
def metadata(b,at=0):
    t,flags,pos=tag(b,at)
    if t!=6 or len(flags)!=8: raise ValueError('unexpected flags')
    fl=struct.unpack_from('<I',flags)[0]
    t,dims,next_at=tag(b,pos)
    if t not in (5,6) or len(dims)<8 or len(dims)%4: raise ValueError('unexpected dimensions')
    d=tuple(np.frombuffer(dims,dtype='<i4'))
    if len(d)>6 or any(x<0 for x in d): raise ValueError('invalid dimensions')
    t,name,tail=tag(b,next_at)
    if t not in (1,2,16): raise ValueError('unexpected name encoding')
    return fl,d,bytes(name).decode('utf-8'),tail
def needed(path):
    return any(s[:len(path)]==path for s in WANTED|TIME)
def matrix(b,path,out,depth=0):
    fl,d,name,pos=metadata(b)
    if depth==0: path=(name,)
    if not needed(path): return
    if fl&2048: raise ValueError(f'complex not expected for {path}')
    if fl&255==2:
        if math.prod(d)!=1: raise ValueError(f'non-scalar struct {path}: {d}')
        t,sz,pos=tag(b,pos)
        if t!=5 or len(sz)!=4: raise ValueError('unexpected field size')
        n=struct.unpack('<i',sz)[0]
        t,keys,pos=tag(b,pos)
        if t!=1 or not 1<=n<=128 or len(keys)%n: raise ValueError('unexpected struct fields')
        fields=[bytes(keys[i:i+n]).rstrip(b'\0').decode('utf-8') for i in range(0,len(keys),n)]
        if len(set(fields))!=len(fields): raise ValueError('duplicate MAT field')
        if path in (('IMU','LFA'),('IMU','RFA')):
            print('published IMU fields',path[1],fields,flush=True)
        for k in fields:
            ty,v,pos=tag(b,pos)
            if ty!=14: raise ValueError(f'unexpected nested type for {k}')
            if path in (('IMU','LFA'),('IMU','RFA')) and k.lower() in ('gyr','gyro','gyroscope'):
                k='Gyro'
            if needed(path+(k,)): matrix(v,path+(k,),out,depth+1)
        return
    if fl&255 not in range(6,16): raise ValueError(f'expected numeric MAT {path}')
    t,val,_=tag(b,pos)
    if t not in MI_DT: raise ValueError('unexpected numeric type')
    a=np.frombuffer(val,MI_DT[t])
    if a.size!=math.prod(d): raise ValueError('MAT vector dimensions mismatch')
    if path in out: raise ValueError('duplicate selected path')
    out[path]=a.reshape(d,order='F').copy()
def unpack(data):
    b=memoryview(data)
    if b[:19].tobytes()!=b'MATLAB 5.0 MAT-file' or b[126:128].tobytes()!=b'IM': raise ValueError('not little endian MAT 5')
    out={}; names=[]; at=128
    while at<len(b):
        t,value,at=tag(b,at)
        if t==15:
            peer=zlib.decompressobj()
            peek=peer.decompress(value,512)
            vt,ln=struct.unpack_from('<II',peek,0)
            if vt!=14 or ln>384_000_000: raise ValueError('invalid compressed MAT wrapper')
            fl,d,name,_=metadata(memoryview(peek),8)
            names.append((name,d))
            if needed((name,)):
                tail=peer.decompress(peer.unconsumed_tail,ln+17)
                if not peer.eof or peer.unused_data or peer.unconsumed_tail: raise ValueError('compressed MAT data did not end exactly')
                raw=memoryview(peek+tail)
                ty,matrix_bytes,_=tag(raw,0)
                if ty!=14 or len(matrix_bytes)!=ln: raise ValueError('inside compressed wrong element')
                matrix(matrix_bytes,(),out)
        elif t==14:
            fl,d,name,_=metadata(value)
            names.append((name,d))
            if needed((name,)): matrix(value,(),out)
        else:
            raise ValueError(f'unexpected MAT top-level tag {t}')
    missing=WANTED-set(out)
    if missing: raise ValueError(f'missing data fields: {sorted(missing)}; top-level arrays: {names}')
    return out, names
