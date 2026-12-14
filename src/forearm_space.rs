//! Writer registration via same-serial paired physical probe/readback.
//! Pairs must first pass independent receipt/dwell attestation; a matching HMD
//! universe alone or a single suggested Standing pose cannot create a map.
type V=[f64;3];
type M=[V;3]; // basis columns
#[derive(Clone,Copy)]
pub(crate) struct Pose{pub point:V,pub basis:M}
#[derive(Clone,Copy,PartialEq,Eq)]
pub(crate) struct Context{pub universe:u64,pub basis_digest:[u8;32],pub side:u8,pub driver_digest:[u8;32]}
pub(crate) struct Dwell{pub context:Context,pub sequence:u64,pub writer:Pose,pub standing:Pose}
pub(crate) struct Mapping{context:Context,r:M,t:V}
fn dot(a:V,b:V)->f64{a.into_iter().zip(b).map(|(x,y)|x*y).sum()}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn norm(a:V)->f64{dot(a,a).sqrt()}
fn mv(m:M,v:V)->V{std::array::from_fn(|i|dot([m[0][i],m[1][i],m[2][i]],v))}
fn tr(x:M)->M{std::array::from_fn(|i|std::array::from_fn(|j|x[j][i]))}
fn valid(p:Pose)->bool{
    norm(p.point)<25. && p.basis.into_iter().all(|v|(norm(v)-1.).abs()<1e-4)
        && (dot(cross(p.basis[0],p.basis[1]),p.basis[2])-1.).abs()<1e-4
}
impl Mapping{
    pub(crate) fn fit(fit:&Dwell,held_out:&[Dwell])->Option<Self>{
        if held_out.len()<3 || !valid(fit.writer) || !valid(fit.standing) ||
            fit.context.universe==0 || !matches!(fit.context.side,1|2) ||
            fit.context.basis_digest==[0;32] || fit.context.driver_digest==[0;32]{return None;}
        let r=tr(fit.standing.basis).map(|column|mv(fit.writer.basis,column));
        let m=Self{context:fit.context,r,t:sub(fit.writer.point,mv(r,fit.standing.point))};
        let mut seq=fit.sequence;
        for (i,p) in held_out.iter().enumerate(){
            if seq==0 || p.sequence<=seq || !valid(p.writer) ||
               norm(sub(p.standing.point,fit.standing.point))<0.08 ||
               held_out.get(..i)?.iter().any(|q|norm(sub(p.standing.point,q.standing.point))<0.04){return None;}
            let mapped=m.apply(p.context,p.standing)?;
            if norm(sub(mapped.point,p.writer.point))>0.010 ||
                mapped.basis.iter().zip(p.writer.basis).any(|(a,b)|dot(*a,b)<0.99939){return None;}
            seq=p.sequence;
        }
        Some(m)
    }
    pub(crate) fn apply(&self,c:Context,p:Pose)->Option<Pose>{
        if c!=self.context || !valid(p){return None;}
        let v=mv(self.r,p.point);
        let q=Pose{point:std::array::from_fn(|i|v[i]+self.t[i]),basis:p.basis.map(|x|mv(self.r,x))};
        valid(q).then_some(q)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn exact_different_worlds_and_heldout_fences(){
        let c=Context{universe:7,basis_digest:[1;32],side:1,driver_digest:[2;32]};
        let s=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
        let r=[[0.,1.,0.],[-1.,0.,0.],[0.,0.,1.]];
        let row=|i:u64,p:V|Dwell{context:c,sequence:i,standing:Pose{point:p,basis:s},
          writer:Pose{point:[2.-p[1],0.7+p[0],p[2]-1.],basis:r}};
        let f=row(1,[0.,1.,0.]);
        let mut held=[row(2,[0.2,1.,0.]),row(3,[0.,1.3,0.]),row(4,[0.,1.,0.4])];
        let m=Mapping::fit(&f,&held);
        assert!(m.as_ref().and_then(|m|m.apply(c,held[2].standing)).is_some());
        assert!(m.as_ref().and_then(|m|m.apply(Context{universe:8,..c},held[2].standing)).is_none());
        held[2].writer.point[2]+=0.02;
        assert!(Mapping::fit(&f,&held).is_none());
    }
}
