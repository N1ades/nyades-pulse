from __future__ import annotations
import hashlib, io, re, struct, subprocess, xml.etree.ElementTree as ET, zipfile, zlib
import numpy as np
from pathlib import Path
RECID=19632046
BASE=f'https://zenodo.org/api/records/{RECID}/files/'
TRIALS=('Walking_3KPH_0','Side_Squat_1')
OFFICIAL_SIZE={1:1848588011,2:1849459401,3:1903158226,4:1853704491,5:1845519109,6:1829055623,7:1843943211,8:1843205692,9:1848069759,10:1844517747,11:1838656385,12:1838009425}
OFFICIAL_MD5_XLSX='d80c177353a662831f417f48a78b582b'
CURL=['curl.exe','--fail','--silent','--show-error','--location','--proto','=https','--proto-redir','=https','--retry','2','--retry-delay','2','--connect-timeout','12']
def response(url,expected,range_=None):
    args=CURL+['--max-time','90','--max-filesize',str(expected)]
    if range_ is not None:
        lo,hi,size=range_; assert hi-lo+1==expected and 0<=lo<=hi<size
        args+=['--range',f'{lo}-{hi}']
    # Read headers privately only to verify HTTP byte range; never emit cookies.
    proc=subprocess.run(args+['--include','--',url],capture_output=True,check=True)
    b=proc.stdout
    while b.startswith(b'HTTP/'):
        hdr,sep,body=b.partition(b'\r\n\r\n')
        if not sep or len(hdr)>65536: raise ValueError('invalid HTTP response')
        b=body
        status=int(hdr.split(b'\r\n',1)[0].split()[1])
        if status==200 and b.startswith(b'HTTP/'): continue
        if status in (301,302,303,307,308) and b.startswith(b'HTTP/'): continue
        break
    if len(b)!=expected or (range_ is not None and
        (status!=206 or re.search(rb'^content-range:\s*'+f'bytes {lo}-{hi}/{size}'.encode()+rb'\r?$',hdr,re.I|re.M) is None)):
        raise ValueError(f'not an exact official byte response; got {status} {len(b)}, wanted {expected}')
    return b
class RangeFile(io.RawIOBase):
    def __init__(self,url,size): self.url=url; self.size=size; self.pos=0; self.ranges={}
    def tell(self): return self.pos
    def seekable(self): return True
    def readable(self): return True
    def seek(self, offset, whence=0):
        self.pos=(0,self.pos,self.size)[whence]+offset
        if self.pos < 0: raise ValueError('seek')
        return self.pos
    def read(self, length=-1):
        block=131072; end=self.size if length<0 else min(self.size,self.pos+length)
        acc=bytearray()
        while self.pos<end:
            # Suffix uses exactly 128 KiB, which both official routes support.
            if self.pos>=self.size-block:
                lo=self.size-block; hi=self.size-1
            else:
                lo=self.pos//block*block; hi=min(self.size-1,lo+block-1)
            if lo not in self.ranges:
                self.ranges[lo]=response(self.url,hi-lo+1,(lo,hi,self.size))
            b=self.ranges[lo][self.pos-lo:end-lo]
            if not b: raise ValueError('range read did not advance')
            acc+=b; self.pos+=len(b)
        return bytes(acc)
    def readinto(self,b):
        x=self.read(len(b)); b[:len(x)]=x; return len(x)
def dropout_table():
    b=response(BASE+'Supplementary%20Table.xlsx/content',66425)
    assert hashlib.md5(b).hexdigest()==OFFICIAL_MD5_XLSX
    ns={'m':'http://schemas.openxmlformats.org/spreadsheetml/2006/main'}
    with zipfile.ZipFile(io.BytesIO(b)) as z:
        assert z.testzip() is None
        wb=ET.fromstring(z.read('xl/workbook.xml'))
        tabs=[s.attrib.get('name') for s in wb.find('m:sheets',ns)]
        assert tabs.index('IMU dropout')==1
        shared=[''.join(t.itertext()) for t in ET.fromstring(z.read('xl/sharedStrings.xml')).findall('m:si',ns)]
        tab=ET.fromstring(z.read('xl/worksheets/sheet2.xml'))
        rows=[]
        for row in tab.findall('m:sheetData/m:row',ns):
            out={}
            for c in row.findall('m:c',ns):
                v=c.find('m:v',ns)
                if v is not None:
                    key=re.fullmatch(r'([A-Z]+)\d+',c.attrib['r'])[1]
                    out[key]=shared[int(v.text)] if c.attrib.get('t')=='s' else v.text
            rows.append(out)
        assert [rows[0][k] for k in ('A','B','G','M')]==['subject','trial_name','RFA','LFA']
        v={(int(x['A']),x['B']):(int(x['G']),int(x['M'])) for x in rows[1:]}
        assert len(v)==264
        return v
def select_trial(table):
    return min(i for i in OFFICIAL_SIZE if all(table[(i,t)]==(0,0) for t in TRIALS))
def open_archive(subject,web=False):
    key=f'S{subject:02d}'
    url=(f'https://zenodo.org/records/{RECID}/files/{key}.zip?download=1' if web else BASE+f'{key}.zip/content')
    reader=RangeFile(url,OFFICIAL_SIZE[subject])
    return reader,zipfile.ZipFile(reader)
def member(reader,z,subject,trial,just_header=False):
    key=f'S{subject:02d}'
    assert trial in TRIALS
    inf=z.getinfo(f'{key}/{key}_{trial}.mat')
    assert inf.compress_size < 112_000_000 and inf.file_size < 113_000_000 and inf.compress_type==zipfile.ZIP_DEFLATED
    reader.seek(inf.header_offset)
    sig,_,flags,kind,_,_,_,_,_,ln,le=struct.unpack('<4s5H3I2H',reader.read(30))
    assert sig==b'PK\x03\x04' and not flags&1 and kind==inf.compress_type
    assert reader.read(ln).decode('utf-8')==inf.filename
    payload=inf.header_offset+30+ln+le
    assert payload+inf.compress_size<=z.start_dir
    if just_header:
        reader.seek(payload)
        return zlib.decompressobj(-15).decompress(reader.read(8192),4096)
    packed=response(reader.url,inf.compress_size,(payload,payload+inf.compress_size-1,reader.size))
    dec=zlib.decompressobj(-15)
    data=dec.decompress(packed,inf.file_size+1)
    if not dec.eof or dec.unused_data or dec.unconsumed_tail or len(data)!=inf.file_size or zlib.crc32(data)!=inf.CRC:
        raise ValueError('official member CRC/size mismatch')
    print(f'{inf.filename}: decoded {len(data)} B, compressed={inf.compress_size}, CRC32={inf.CRC:08x}, SHA256={hashlib.sha256(data).hexdigest()}',flush=True)
    return data
