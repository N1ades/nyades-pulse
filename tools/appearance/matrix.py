"""Deterministic matrix for hidden --audit old-pairs/final-matrix. No OS window source."""
from pathlib import Path
import csv
root=Path("target/appearance")
routes="pulse touch rules output device alerts health media studio faces".split()
palettes="Dark Light Violet Rose Ocean Forest Custom".split()
cases=[]
def case(route,theme,alpha=70,blur=60,hue=0,solid=0,still=0,dpi=100,state="normal",active=1,scene="sheet",pair=False):
    row=[len(cases)+1,route,theme,alpha,blur,hue,solid,still,dpi,state,active,scene,"pair" if pair else "-"]
    assert row[1:12] not in [q[1:12] for q in cases],row
    cases.append(row)
# 7 themes on every actual route. Alternating high-frequency light/dark windows,
# rendered screenshot, displaced second app, chart and sparse backdrops.
scenes=["sheet","code","art","copy","screen","paper","night"]
for i,route in enumerate(routes):
    for j in range(7):
        a,b,h= [(70,60,0),(20,80,0),(35,50,-180),(50,40,120),(70,100,-94),(36,40,180),(70,72,48)][j]
        case(route,j,a,b,h,dpi=[100,125,150][(i+j)%3],scene=scenes[(i+j*2)%7],pair=j in (0,1))
# Opacity endpoints and accessibility overrides; every single page.
for i,route in enumerate(routes):
    case(route,i%2,0,60,dpi=100,state="normal",scene=["sheet","code","chart","screen","copy"][i%5],pair=i<3)
    case(route,(i+1)%2,100,60,dpi=125,state="keyboard",scene="art")
    case(route,(i+2)%7,20,90,solid=1,still=1,dpi=150,state="normal",scene="sheet")
# Popup and custom editors; keyboard, all accent extremes, endpoints and paused blur.
for j,(a,b,h) in enumerate([(0,60,-180),(1,100,180),(20,0,-80),(35,45,0),(36,1,55),(99,99,-36),(100,70,0)]):
    case("appearance",j,a,b,h,dpi=[100,125,150][j%3],scene=scenes[j],pair=True)
for j in range(4):
    case(f"picker{j}",6,[0,20,70,70][j],[80,50,100,60][j],hue=40*j,dpi=[125,150,100,125][j],scene=["sheet","art","copy","code"][j],pair=j==3)
for j in range(7):
    case("appearance",j,70,60,0,solid=int(j==2),still=int(j in (3,6)),dpi=125,state="collision" if j==6 else "keyboard",scene="copy")
for v in ["tools","source"]:
    for theme,a in [(0,0),(1,20),(4,70)]:
        case(v,theme,a,80,dpi=[100,125,150][(theme+1)%3],scene=["code","copy","art"][theme%3],pair=(theme==1))
for k,ss in {
"pulse":"offline watch timeout help waiting windows reader collapsed fallback",
"device":"missing watch offline timeout","touch":"preview timing hover down offline","rules":"saved list repair repair-confirm hover down",
"output":"offline error","alerts":"notification offline","health":"alarm offline",
"media":"clear forget account transfer delete-song delete-app offline",
"studio":"photo","studio-video":"normal","clock":"normal","widgets":"normal","layers":"normal","wear":"normal",
"faces":"delete-face package offline","video":"normal"}.items():
    for s in ss.split():
        i=len(cases)
        case(k,(i+3)%7,[20,50,70,90][i%4],(i%4+1)*20,hue=(-30,0,90)[i%3],dpi=[100,125,150][i%3],state=s,active=int(s not in ("waiting","collapsed")),scene=scenes[i%7],pair=k in ("clock","widgets","layers","wear","video") or s in ("transfer","preview","repair"))
for k,scene in [("pulse","sheet"),("touch","screen"),("rules","copy"),("appearance","chart")]:
    for b in [0,50,100]:
        case(k,0,20,b,dpi=125,scene=scene)
for j,(a,b,r,m) in enumerate([(70,0,0,0),(70,50,0,0),(70,100,0,0),(70,60,1,0),(70,60,0,1),(70,60,1,1)]):
    case("appearance",1,a,b,solid=r,still=m,dpi=150,scene="sheet")
# Paired controls: hold the blur kernel fixed while alpha changes, then check
# no-fill hover and down against a pasted second Pulse window.
for a in [1,70]:case("pulse",0,a,50,dpi=125,scene="sheet")
case("appearance",0,20,50,dpi=125,scene="screen",state="fallback")
case("appearance",1,35,100,dpi=150,scene="copy",state="keyboard")
for route in ("touch","rules"):
    for st in ("normal","hover","down"):
        case(route,0,0,60,dpi=125,scene="copy",state=st)
case("pulse",0,70,50,dpi=125,scene="sheet",state="reader")
case("appearance",1,20,60,dpi=125,scene="screen",state="blur-focus")
case("media",0,70,60,dpi=100,scene="sheet",state="speaker-prompt")
case("media",1,20,80,dpi=125,scene="code",state="mic-prompt")
case("rules",0,70,60,dpi=150,scene="copy",state="remove")
# Repeated black-theme views over a white document and a dark editor.
# Identical DPI, fill, blur, accent and data, including the independent v2 baseline.
for route in ("rules","touch","pulse","appearance"):
    for scene in ("sheet","code"):
        if route=="pulse" and scene=="sheet":continue # exact existing sample 001
        case(route,0,70,60,dpi=100,scene=scene)
for route in ("rules","touch","pulse"):
    case(route,0,70,60,dpi=100,scene="art")
for route in ("rules","touch","pulse","appearance"):
    case(route,0,20,60,dpi=100,scene="sheet")
for route in ("rules","pulse"):
    case(route,0,70,60,dpi=100,scene="copy")
for variant in ["hover","down"]:
    case("rules",0,70,60,dpi=100,scene="sheet",state=variant)
for route in ["device","alerts","studio","media"]:
    case(route,0,70,60,dpi=100,scene="code")
# Override-only Windows fixtures; these do not change a user profile.
case("appearance",0,35,60,dpi=100,scene="sheet",state="system-still")
case("appearance",0,20,60,dpi=125,scene="sheet",state="system-solid")
case("appearance",0,0,60,dpi=150,scene="code",state="system-contrast")
case("rules",0,35,60,dpi=100,scene="code",state="system-contrast")
if __name__=="__main__":
    root.mkdir(exist_ok=True,parents=True)
    with (root/"matrix.tsv").open("w",encoding="utf-8",newline="") as f:
        csv.writer(f,delimiter="\t",lineterminator="\n").writerows([["id","route","theme","opacity","blur","hue","solid","still","dpi","state","active","scene","baseline"],*cases])
    print("captures",len(cases),"pairs",sum(t[-1]=="pair" for t in cases))
