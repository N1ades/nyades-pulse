"""Predefined-length attrition only. No fitting and no modification to optical.py."""
from collections import Counter
import json
from pathlib import Path
import subprocess, sys
import numpy as np
P=Path(__file__).resolve().parent
sys.dont_write_bytecode=True
sys.path.insert(0,str(P.parent/'auto-elbow-temporal'/'heldout'))
import temporal_qa as qa
frozen=(P/'optical-results.json').read_bytes()
assert qa.sha(frozen)=='d61d0e827d9f8cde17550e74ccc13ce3ce8cc6a852dfc881c68944bbe0b03875'
study=json.loads(frozen)
runner=Path(sys.argv[1]).resolve()
assert qa.checked_sha(runner,study['runner'])
qa.fetch_study.TRIALS=('Weight_Shift_1','Squat_Jump_1')
def reason(v,side,use_wrist):
    h,hand,right,forward,up,waist,wrist=np.split(v[:,:21],7,axis=1)
    target=wrist if use_wrist else hand
    length=.26 if use_wrist else .33
    flat=right.copy()
    flat[:,1]=0.
    axis=flat/np.maximum(qa.mag(flat)[:,None],1.e-10)
    outward=axis*(1 if side=='R' else -1)
    # Mirror the prior without importing or modifying its thresholds.
    y=np.array([0.,1.,0.])
    shoulder=h+outward*.18-y*.23-np.cross(y,axis)*.07
    delta=target-shoulder
    reach=qa.mag(delta)
    aim=.65*outward-y
    transverse=qa.mag(np.cross(delta,aim))/qa.mag(aim)
    categories=np.full(len(v),'accepted',dtype='<U32')
    def fail(mask,name):
        categories[mask&(categories=='accepted')]=name
    fail((qa.mag(h)<=1e-6)|(qa.mag(hand)<=1e-6),'zero')
    fail((qa.mag(flat)<=.30)|(np.abs(np.sum(right*forward,axis=1))>=.02)|
        (np.abs(qa.mag(right)-1)>=.02)|(np.abs(qa.mag(up)-1)>=.02)|(np.abs(qa.mag(forward)-1)>=.02),'heading')
    if use_wrist:
        fail((qa.mag(wrist)<1.e-6)|(qa.mag(wrist-hand)>.30),'wrist_guard')
    fail(reach<abs(.31-length),'too_short')
    fail(reach>.31+length,'beyond_model_reach')
    fail(transverse<=.05,'undefined_bend')
    return categories
def predict(data,side):
    keys=qa.predictor_paths(side)|{('Marker',side+'WRA'),('Marker',side+'WRB')}
    assert keys.isdisjoint(qa.truth_paths('R')|qa.truth_paths('L'))
    mat,_=qa.read_fields(data,keys)
    sample=qa.prepare(mat,side)
    a,b=[qa.coords(qa.vec(mat,'Marker.'+side+k)) for k in ('WRA','WRB')]
    ok=sample.optical & qa.good(a) & qa.good(b) & (qa.mag(a)>1e-8) & (qa.mag(b)>1e-8) & (qa.mag(a-b)>.009)
    values=np.column_stack((sample.pose,np.where(sample.waist_valid[:,None],sample.waist,0),
                            (a+b)/2,sample.waist_valid))[ok]
    assert np.isfinite(values).all() and len(values)
    lines=''.join(' '.join(map(str,row))+'\n' for row in values)
    proc=subprocess.run([str(runner),'0' if side=='L' else '1'],text=True,capture_output=True,
                        input=lines,encoding='ascii',timeout=90,check=True)
    parsed=np.fromstring(proc.stdout,sep=' ').reshape(len(values),4,3)
    assert np.all(np.isfinite(parsed).all(axis=2)|np.isnan(parsed).all(axis=2))

    pair=[]
    for col,wrist in ((0,False),(2,True)):
        category=reason(values,side,wrist)
        assert np.array_equal(category=='accepted', np.isfinite(parsed[:,col,0])), (side,col)
        pair.append(category)
    return ok,np.stack(pair,axis=1)
def read(subject,trial):
    # Some official archives omit the outer Sxx directory. Accept only the
    # unique exact basename or that basename inside the exact Sxx directory.
    stem=f'S{subject:02d}'
    want=f'{stem}/{stem}_{trial}.mat'
    errors=[]
    for web in (False,True):
        try:
            stream,archive=qa.fetch_study.open_archive(subject,web)
            with stream,archive:
                names=[n for n in archive.namelist() if n in (want,want.split('/')[1])]
                assert len(names)==1
                get=archive.getinfo
                archive.getinfo=lambda n:get(names[0] if n==want else n)
                return qa.fetch_study.member(stream,archive,subject,trial)
        except Exception as e:
            errors.append(str(e))
    raise RuntimeError(errors)

def count(pair):
    return {'eligible':len(pair),
        'raw':dict(Counter(pair[:,0].tolist())),
        'wrist':dict(Counter(pair[:,1].tolist())),
        'pairs':dict(Counter(a+' / '+b for a,b in pair))}
out={'source_sha256':qa.sha(frozen),'runner':study['runner'],'matched_masks':True,'trials':{}}
whole=[]
for name,ref in study['trials'].items():
    s,t=name.split('_',1)
    data=read(int(s[1:]),t)
    assert qa.sha(data)==ref['sha256']
    predictions={side:predict(data,side) for side in 'LR'}
    results=[]
    for side,(valid,choices) in predictions.items():
        labels,_=qa.read_fields(data,qa.truth_paths(side))
        truth=qa.prepare_truth(labels,side)
        results.append(choices[truth.valid[valid]])
    del data
    pair=np.concatenate(results)
    numbers=count(pair)
    assert numbers['eligible']==ref['metrics']['eligible']
    assert numbers['pairs']['accepted / accepted']==ref['metrics']['wrist_oracle_31_26']['common']
    out['trials'][name]=numbers
    whole.append(pair)
out['aggregate']=count(np.concatenate(whole))
print(out['aggregate'])
(P/'optical-coverage.json').write_text(json.dumps(out,indent=2)+'\n',encoding='utf-8')
