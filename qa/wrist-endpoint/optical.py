"""Frozen optical sensitivity protocol; aggregate only; no BLE, OpenVR or hidden poses."""
from pathlib import Path
import hashlib, json, subprocess, sys
import numpy as np
P=Path(__file__).resolve().parent
sys.dont_write_bytecode=True
sys.path.insert(0,str(P.parent/'auto-elbow-temporal'/'heldout'))
import temporal_qa as qa
assert qa.sha((P/'optical-protocol.md').read_bytes())=='46539b6191c5447c7a5248ff219a39c351de00a5246901358ba921988115e89d'
trials=('Weight_Shift_1','Squat_Jump_1')
assert len(sys.argv)==3
runner,expected=Path(sys.argv[1]).resolve(),sys.argv[2].lower()
assert qa.checked_sha(runner,expected)
qa.fetch_study.TRIALS=trials
modes=('raw_cluster_31_33','waist_cluster_31_33','wrist_oracle_31_26','wrist_control_31_33')
def stats(d):
    return {'median':round(float(np.median(d)),4),'p95':round(float(np.percentile(d,95)),4),
            'gt5':int((d>5).sum())} if len(d) else None
def metrics(errors):
    result={'eligible':len(errors)}
    a=errors[:,0]
    for j,key in enumerate(modes):
        b=errors[:,j]
        va,vb=np.isfinite(a),np.isfinite(b)
        pair=va&vb
        result[key]=dict(accepted=int(vb.sum()),coverage_pct=round(float(vb.mean())*100,4),
            gained=int((vb&~va).sum()),lost=int((va&~vb).sum()),all_cm=stats(b[vb]),
            common=int(pair.sum()),paired_raw_cm=stats(a[pair]),paired_candidate_cm=stats(b[pair]))
    return result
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
    return ok,parsed
def evaluate(data):
    predictions={s:predict(data,s) for s in 'LR'}
    errors=[]
    for s,(valid,points) in predictions.items():
        labels,_=qa.read_fields(data,qa.truth_paths(s))
        truth=qa.prepare_truth(labels,s)
        e=qa.mag(points-truth.elbow[valid,None,:])*100
        errors.append(e[truth.valid[valid]])
    return np.concatenate(errors)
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
report={'record':'https://doi.org/10.5281/zenodo.19632046','license':'CC BY 4.0','runner':expected,
        'adapter':qa.sha(Path(__file__).read_bytes()),'protocol':qa.sha((P/'optical-protocol.md').read_bytes()),'trials':{}}
all_errors=[]
for s in (4,5):
    for t in trials:
        data=read(s,t)
        errors=evaluate(data)
        report['trials'][f'S{s:02d}_{t}']={'sha256':qa.sha(data),'metrics':metrics(errors)}
        all_errors.append(errors)
        print(f'S{s:02d} {t}: {len(errors)} eligible arm frames',flush=True)
        del data
assert qa.checked_sha(runner,expected)
report['aggregate']=metrics(np.concatenate(all_errors))
print(json.dumps(report['aggregate'],indent=1))
(P/'optical-results.json').write_text(json.dumps(report,indent=2)+'\n',encoding='utf-8')
