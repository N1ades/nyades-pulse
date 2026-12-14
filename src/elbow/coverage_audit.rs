use super::super::tests::{path,rows};
use super::*;
#[test]
fn sweep_live_pairs_provenance() {
    let mut counts=[0usize;10]; let mut approx=0; let mut ab=0.0_f64; let mut moving=[0usize;3]; let mut largest=0.0_f64;
    let start=Instant::now();
    for dx in -7..=7 {
        for z in 0..31 {
            let mut outputs=[None::<V>;3];
            for a in -1i32..=1 {
                let mut t=Tracker::default(); let mut candidate=crate::forearm_tracking::Approximation::default();
                for i in 0..49 {
                    let at=start+Duration::from_millis(i*203/2);
                    let (mut p,mut g)=path(i);
                    p.at=at;
                    if i>=42 {
                        p.hand[0]+=dx as f64*0.016;
                        p.hand[2]=-0.10-z as f64*0.016; 
                        let gx=(0.63+0.07*a as f64).clamp(0.,1.);
                        g=[gx,(1.-gx*gx).sqrt(),0.];
                    }
                    assert_eq!(t.ingest(at,p,false,(7,8),&rows(at,i,g,if i%7==0 {80}else{0})),Ingest::Good);
                    let f=t.advance(at,p,false,None);
                    let trial=candidate.observe(&f,at);
                    if i==48 {
                        let m=model(p,false);
                        let cue=t.usable_cue(at,p);
                        let arc=m.zip(cue).and_then(|(m,c)|Arc::fit(m,c.limits,false));
                        let idx=if m.is_none(){0}
                          else if f.baseline.is_none(){1}
                          else if cue.is_none(){2}
                          else if arc.is_none(){3}
                          else if arc.unwrap().excluded_height()<MODEL_METRES{4}
                          else if matches!(f.diagnostic.views[2].state,ViewState::Ambiguous){5}
                          else if crate::forearm_tracking::from_live(&f,at).is_some(){6}
                          else {7};
                        counts[idx]+=1; if let Some(q)=trial { approx+=1; outputs[(a+1) as usize]=Some(q.midpoint.point);
                            let mut prev=q.midpoint.point;
                            let mut sequential=true;
                            for k in 1..=8 {
                                let instant=at+Duration::from_millis(12*k);
                                let mut motion=Pose{at:instant,..p};
                                // Same steady wrist evidence, hand moves ~0.23 m/s.
                                motion.hand[0]+=0.0025*k as f64;
                                motion.hand[1]-=0.0012*k as f64;
                                let moving_frame=t.advance(instant,motion,false,None);
                                moving[0]+=1;
                                if crate::forearm_tracking::from_live(&moving_frame,instant).is_some(){moving[1]+=1;}
                                if let Some(q)=candidate.observe(&moving_frame,instant) {
                                    moving[2]+=1;
                                    if sequential {
                                        let jump=len(sub(q.midpoint.point,prev));
                                        assert!(jump<=0.028_001,"12ms jump: {jump}");
                                        largest=largest.max(jump);
                                    }
                                    prev=q.midpoint.point;
                                    sequential=true;
                                } else {sequential=false;}
                            }
                        }
                        let late=at+Duration::from_millis(201);
                        let s=t.advance(late,Pose{at:late,..p},false,None);
                        assert!(crate::forearm_tracking::from_live(&s,late).is_none()); assert!(candidate.observe(&s,late).is_none());
                    }
                }
            }
            for i in 0..3 { for j in i+1..3 { if let Some((a,b))=outputs[i].zip(outputs[j]) { ab=ab.max(len(sub(a,b))); } } }
        }
    }
    assert!(approx>100 && approx<1320 && ab>=0.003, "approx {approx} same-optical A/B {ab}");
    assert!(moving[2]>500 && moving[2]>moving[1]); println!("approx {approx}; same-optical A/B {ab}; moving total/strict/approx {moving:?}; max 12ms jump {largest}");
    println!("unreachable, geometric_singularity, absent_cue, conflict, weak_cue, ambiguous, bounded, other: {counts:?}");
}

