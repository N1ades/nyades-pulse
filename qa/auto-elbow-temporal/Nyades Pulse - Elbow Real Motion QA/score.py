from __future__ import annotations
import hashlib, json, math, sys, subprocess
from collections import Counter
import numpy as np
from pathlib import Path
from fetch_study import dropout_table,select_trial,open_archive,member,TRIALS,RECID,OFFICIAL_MD5_XLSX,OFFICIAL_SIZE
from mat_v5 import unpack,TIME
P=Path(__file__).resolve().parent
RC27='0a086bc9e3faad1c21e66ceb385b5fb4a86763a1'
CORE_SHA='e36f3d6ddc70f99752c459c38f4f4bb91d9f180a7af00475392e32bc67db564e'
REPLAY_SHA='a4a7b715253c79506a463b24006404477e3c8700771e4b338d1129e80803e52e'
def sha(data): return hashlib.sha256(data).hexdigest()
def mag(q): return np.linalg.norm(q,axis=-1)
def unit(q):
    with np.errstate(divide='ignore',invalid='ignore'):
        return q/mag(q)[...,None]
def good(q): return np.isfinite(q).all(axis=tuple(range(1,q.ndim)))
def coords(in_): return in_[..., [0,2,1]] * [1,1,-1]
def vec(mat,path): 
    a=mat[tuple(path.split('.'))]
    if a.ndim!=2 or a.shape[0]!=3: raise ValueError(f'{path} not 3xN: {a.shape}')
    return a.T.astype('d')
def rotation(mat,path):
    a=mat[tuple(path.split('.'))]
    if a.ndim!=3 or a.shape[:2]!=(3,3): raise ValueError(f'{path} not 3x3xN: {a.shape}')
    return np.moveaxis(a,-1,0).astype('d')
def prepared(mat,side,gyro_gain):
    def mark(name): return coords(vec(mat,f'Marker.{name}'))
    top=[mark(name) for name in ('RFHD','LFHD','RBHD','LBHD')]
    head=(top[0]+top[1])/2
    right=unit((top[0]+top[2])-(top[1]+top[3]))
    fw0=head-(top[2]+top[3])/2
    forward=unit(fw0-(right*fw0).sum(axis=1)[:,None]*right)
    hand=coords(vec(mat,f'IMU.{side}HA.IMUPos'))
    q=rotation(mat,f'IMU.{side}HA.IMURot')
    up=unit(coords(q[:,:,2]))
    xyz=[coords(vec(mat,f'IMU.{side}HA.Marker{k}')) for k in range(1,4)]
    relation=np.cross(xyz[1]-xyz[0],xyz[2]-xyz[0])
    det=np.full(len(q), np.nan)
    finite_q=good(q)
    det[finite_q]=np.linalg.det(q[finite_q])
    orient=(np.linalg.norm(q.swapaxes(1,2)@q-np.eye(3),axis=(1,2))<=.04)&(np.abs(det-1)<.03)
    hp=[good(x)&(mag(x)>1e-8) for x in top+xyz]
    optic=good(head)&good(right)&good(forward)&good(hand)&good(up)&(mag(relation)>1e-6)&orient
    for v in hp: optic &= v
    acc=vec(mat,f'IMU.{side}FA.Acc')
    rate=vec(mat,f'IMU.{side}FA.Gyro')
    inertial=np.concatenate([np.rint(acc * 1024 / 9.80665),np.rint(rate * gyro_gain)],axis=1)
    ok_imu=good(inertial)&(np.abs(inertial)<32767).all(axis=1)&(mag(acc)>1e-9)
    as_int=np.where(ok_imu[:,None],inertial,0).astype(np.int16)
    pose=np.concatenate([head,hand,right,forward,up],axis=1)
    pose[~optic]=0
    e1,e2 = mark(side+'ELBL'), mark(side+'ELBM')
    ref=(e1+e2)/2
    truth=good(e1)&good(e2)&(mag(e1)>1e-8)&(mag(e2)>1e-8)&(mag(e1-e2)>.009)
    true_s=coords(vec(mat,f'Segment.{side}UA.ProxEndPos'))
    wt=(mark(side+'WRA')+mark(side+'WRB'))/2
    return pose,optic,as_int,ok_imu,ref,truth,true_s,wt
def band_score(points,target,reported_width):
    # Recover the full two symmetric arcs, not just discretized samples.
    plusminus=np.asarray(points).reshape((129,2,3))
    u0,u1,p=np.mean(plusminus[[0,-1,64]],axis=1)
    dif=u1-u0
    d=float(mag(dif))
    h=unit(dif)
    spans=mag(plusminus[[0,-1,64],0]-plusminus[[0,-1,64],1])*.5
    b=unit(plusminus[64,0]-p)
    assert d>1e-8 and np.isfinite(b).all() and abs(h@b)<1e-7
    a=(d*d+spans[1]**2-spans[0]**2)/(2*d)
    center=u0+a*h
    r=math.hypot(a,spans[0])
    assert abs(float(mag(plusminus[64,0]-center))-r)<1e-7
    lo,hi=np.clip(np.array([-a,d-a])/r,-1,1)
    x,y=float((target-center)@h),float((target-center)@b)
    c=np.clip(x/math.hypot(x,y) if abs(x)+abs(y)>1e-14 else (lo+hi)/2,lo,hi)
    match=center+r*(c*h+math.copysign(math.sqrt(max(0,1-c*c)),y)*b)
    width=100*abs(u0[1]-u1[1])
    assert abs(width-reported_width)<1e-5
    d=float(mag(target-match))
    sampled=min(mag(plusminus-target).flatten())
    assert d<=sampled+1e-8
    near0=np.clip(0,lo,hi)
    sep=2*r*math.sqrt(max(0,1-near0*near0))
    return d,width,sep,(min(u0[1],u1[1])<=target[1]<=max(u0[1],u1[1]))
def curve_selfcheck():
    x=np.linspace(-.25,.75,129); b=np.sqrt(1-x*x)
    points=np.zeros((129,2,3))
    points[:,:,1]=.2*x[:,None]; points[:,0,2]=.2*b; points[:,1,2]=-.2*b
    r=band_score(points.flatten(),np.array([.05,0,-.2]),20.)
    assert abs(r[0]-.05)<1e-9 and abs(r[2]-.4)<1e-9 and r[3]
    assert band_score(points.flatten(),np.array([.05,0,.2]),20.)==r
def pair_stats(values):
    if not len(values): return None
    return {k:round(float(v),5) for k,v in zip(('median','p95'),np.percentile(values,(50,95)))}
def pct(n,d): return round(100*n/d,5) if d else None
def run_algo(mat,side,scale):
    pose,opt,counts,imu,ref,truth,true_s,wt=prepared(mat,side,scale)
    n=len(pose)
    src=[]
    for i,(par,vec) in enumerate(zip(pose,counts)):
        origin=(i*10,int(opt[i]),int(imu[i]))
        src.append(' '.join([*map(str,origin),*(format(x,'.17g') for x in par),*map(str,vec)]))
    run=subprocess.run([str(P/'frozen-elbow-replay.exe'), side],capture_output=True,encoding='ascii',
                       input='\n'.join(src)+'\n',check=True,timeout=90,cwd=P)
    pred,dis,shoulder=[],[],[]
    path_dist,width,branch_sep,contains_y=[],[],[],[]
    max_accepted=0; observed=0
    reason=Counter()
    angles=[]
    rows=run.stdout.splitlines()
    assert len(rows)==n
    for i,line in enumerate(rows):
        cols=line.split()
        assert int(cols[0])==i*10
        if not opt[i] or not truth[i]:
            reason['missing_independent_optics_or_elbow_ref']+=1
            continue
        if cols[1]=='0':
            reason['infeasible_fixed_length_model_or_pose']+=1
            continue
        assert cols[1]=='1' and len(cols)>=11
        E,S=np.array([float(x) for x in cols[2:5]]),np.array([float(x) for x in cols[5:8]])
        pred.append(E)
        shoulder.append(S)
        dis.append(float(mag(E-ref[i]))*100)
        if np.isfinite(true_s[i]).all() and mag(true_s[i]-ref[i])>.05:
            cosine=unit(E-S)@unit(ref[i]-true_s[i])
            angles.append(float(np.degrees(np.arccos(np.clip(cosine,-1,1)))))
        accepted=int(cols[8])
        max_accepted=max(max_accepted,accepted)
        observed+=int(cols[9])
        if cols[10]=='1':
            assert len(cols)==12+129*2*3
            q,w,s,c=band_score([float(x) for x in cols[12:]],ref[i],float(cols[11]))
            path_dist.append(q*100)
            width.append(w)
            branch_sep.append(s*100)
            contains_y.append(c)
            reason['d3_range']+=1
        else:
            assert len(cols)==11
            key=('point_only_no_fresh_stable_or_associated_imu' if cols[9]=='0' else
                 'point_only_fewer_than_three_accepted_positions' if accepted<3 else
                 'point_only_uninformative_or_unobservable_range')
            reason[key]+=1
    assert sum(reason.values())==n
    eligible=int((opt&truth).sum())
    nband=len(path_dist)
    return {
        'side':side,'scale_counts_per_rad_s':scale,
        'total_frames':n,'eligible_optical_frames':eligible, 'independent_optical_and_truth_coverage_pct':pct(eligible,n),
        'time_s':round(n/100,2),'eligible_time_s':round(eligible/100,2),
        'matched_point_frames':len(dis),'point_coverage_pct_of_eligible':pct(len(dis),eligible),
        'point_error_cm_each_identical':pair_stats(dis),'upper_arm_axis_error_deg_each_identical':pair_stats(angles),
        'upper_arm_scored_frames':len(angles),
        'diagnostic_optical_hand_to_anatomic_wrist_cm':pair_stats(mag(pose[:,3:6][opt]-wt[opt])*100),
        'valid_inertial_samples':int(imu.sum()),'fresh_stable_imu_frames':observed,
        'max_distinct_imu_observations':max_accepted,
        'd3_candidate_frames':nband, 'range_time_s':round(nband/100,2),
        'range_coverage_pct_eligible':pct(nband,eligible),'range_coverage_pct_all':pct(nband,n),
        'range_width_cm':pair_stats(width),'range_mirror_max_sep_cm':pair_stats(branch_sep),
        'nearest_optical_elbow_to_multi_arc_cm':pair_stats(path_dist),
        'pct_range_frames_height_excludes_ref':pct(contains_y.count(False),nband),
        'pct_range_frames_arc_distance_gt_5cm':pct(sum(x>5 for x in path_dist),nband),
        'never_an_output_tracker_pose':True,'frame_classes':dict(reason),
    }
def run():
    assert sha((P/'elbow_rc27.rs').read_bytes())==CORE_SHA
    assert sha((P/'frozen-elbow-replay.exe').read_bytes())==REPLAY_SHA
    curve_selfcheck()
    tab=dropout_table()
    sub=select_trial(tab)
    reader,z=open_archive(sub)
    results=[]
    print('TAKE_SELECTION',sub,[(t,tab[sub,t]) for t in TRIALS],flush=True)
    for trial in TRIALS:
        b=member(reader,z,sub,trial)
        src_sha=sha(b)
        mat,top=unpack(b)
        del b
        n=mat[('IMU','RFA','Acc')].shape[-1]
        cols=[(key,mat[key].shape) for key in sorted(key for key in mat if key in TIME)]
        assert all(mat[k].shape[-1]==n for k in mat if k not in TIME)
        print('parsed',trial,'top_level',top,'observed_clock_fields',cols,'frames',n,flush=True)
        for key in mat.keys()&TIME:
            a=np.asarray(mat[key]).reshape(-1).astype(float)
            if a.size==n and not np.allclose(np.diff(a),.01,atol=1e-8):
                raise ValueError(f'published timestamp {key} does not match 100 Hz')
        entry={'id':f'S{sub:02d}/{trial}','member_sha256':src_sha,'dropout_RFA_LFA':tab[sub,trial],
               'clock':'author synchronized 100Hz independent in lab; last sample delivery each 10',
               'observed_clock_fields':str(cols),'runs':[]}
        for scale in (256,64,1024):
            for side in ('R','L'):
                rr=run_algo(mat,side,scale)
                entry['runs'].append(rr)
                print('OUT',json.dumps({'trial':trial,**rr},allow_nan=False),flush=True)
        results.append(entry)
    result={'frozen_commit':RC27,'core_sha256':CORE_SHA,'standalone_replay_sha256':REPLAY_SHA,
            'source':'Lee & Lee v19632046, CC BY 4.0','official_xlsx_md5':OFFICIAL_MD5_XLSX,
            'archive_expected_bytes':OFFICIAL_SIZE[sub],'archive_full_md5_verified':False,
            'exact_members_crc_size_verified':True,'test_only_no_live_driver':True,'trials':results}
    out=P/'aggregate.json'
    with out.open('x',encoding='utf-8') as f: json.dump(result,f,indent=2,allow_nan=False)
    print('AGGREGATE',sha(out.read_bytes()),flush=True)
if __name__=='__main__': run()
