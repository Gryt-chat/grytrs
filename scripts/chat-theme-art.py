# Draws the vector chat themes: python3 scripts/chat-theme-art.py crates/gryt-core/data/chat-themes
import math, random, sys, json
OUT=sys.argv[1]; W=1024
def r1(x): return f"{x:.1f}".rstrip('0').rstrip('.')
def svg(name,body,defs=""):
    open(f"{OUT}/{name}.svg","w").write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{W}" viewBox="0 0 {W} {W}">'+(f"<defs>{defs}</defs>" if defs else "")+body+"</svg>\n")
def bg(c): return f'<path fill="{c}" d="M0 0h{W}v{W}H0z"/>'
def grad(id,stops): return f'<linearGradient id="{id}" x1="0" y1="0" x2="0" y2="1">'+"".join(f'<stop offset="{o}" stop-color="{c}"/>' for o,c in stops)+'</linearGradient>'
def scatter(rng,step,jit):
    out=[];row=0;y=step*.35
    while y<W+step*.4:
        x=(step*.5 if row%2 else 0)+step*.1
        while x<W+step*.4:
            out.append((x+rng.uniform(-jit,jit),y+rng.uniform(-jit,jit)));x+=step
        y+=step*.84;row+=1
    return out
def at(x,y,rot,s,inner): return f'<g transform="translate({r1(x)} {r1(y)}) rotate({r1(rot)}) scale({s:.2f})">{inner}</g>'

# small drawings around 0,0, about 100 wide
D=["M-46 6L46-34 14 40-4 14zM46-34L-4 14v26l10-16",
"M0-42L12-13 43-11 19 9 27 40 0 23-27 40-19 9-43-11-12-13z",
"M0 0c5-6 14 0 11 9-4 12-22 12-28 0-7-16 6-33 24-32 22 1 35 23 29 43-7 22-32 32-53 24",
"M10-44L-20 6H2L-10 44 24-10H2z",
"M-34-16L0-34 34-16V20L0 40-34 20zM-34-16L0 2 34-16M0 2V40",
"M0 34C-46 2-36-32-14-32-4-32 0-22 0-18 0-22 4-32 14-32 36-32 46 2 0 34z",
"M-38 24L-44-22-20 0 0-32 20 0 44-22 38 24zM-38 36H38",
"M-24 0a24 24 0 1 0 48 0 24 24 0 1 0-48 0M-22-9C-56 4-52 20-20 14 10 8 46-10 44-20 42-28 30-24 21-14",
"M-14 40V-22a14 14 0 0 1 28 0V40zM-14 18h-8a12 12 0 0 1-12-12V-6M14 8h8a12 12 0 0 0 12-12v-10M-20 40H20",
"M-40 0C-30-24-20-24-10 0S10 24 20 0 40-24 46-8",
"M-30 30L-30-20 0-40 30-20 30 30zM-10 30V6H10V30M-40-13L0-42 40-13",
"M-36-6a36 30 0 1 1 26 34L-30 40-26 20A30 30 0 0 1-36-6M-14-8v2M2-8v2M18-8v2"]
def margins(name,paper,line,red,hole,ring,ink,hl):
    s=bg(paper)+f'<path d="'+"".join(f"M0 {y}H{W}" for y in range(28,W,38))+f'" stroke="{line}" stroke-width="1.6"/>'
    s+=f'<path d="M148 0V{W}M156 0V{W}" stroke="{red}" stroke-width="1.8"/>'
    s+="".join(f'<circle cx="70" cy="{y}" r="17" fill="{hole}"/>' for y in range(76,W,152))
    s+=f'<g fill="none" stroke="{ring}"><circle cx="770" cy="650" r="104" stroke-width="13" opacity=".55"/><circle cx="773" cy="647" r="93" stroke-width="3" opacity=".6"/><path d="M690 742a122 122 0 0 0 150 18" stroke-width="5" opacity=".5"/></g>'
    s+=f'<g fill="{hl}"><path d="M250 330q90-8 236-2l-3 27q-120-5-235 3zM560 254q80 4 176-3l2 26q-90 7-176 2z"/></g>'
    s+=f'<g fill="none" stroke="{ink}" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"><path d="M262 480c20-12 28 12 48 0s28 12 48 0 28 12 48 0 28 12 48 0"/>'
    s+=at(600,420,-8,.8,f'<path d="{D[1]}"/>')+at(880,370,12,.8,f'<path d="{D[2]}"/>')+at(330,650,-10,.95,f'<path d="{D[7]}"/>')+at(520,780,8,.8,f'<path d="{D[5]}"/>')+at(500,570,6,.7,f'<path d="{D[3]}"/>')+at(300,210,-6,.8,f'<path d="{D[0]}"/>')+at(850,170,10,.8,f'<path d="{D[6]}"/>')+at(260,880,0,.8,f'<path d="{D[11]}"/>')+at(880,890,-10,.8,f'<path d="{D[8]}"/>')+at(560,110,4,.8,f'<path d="{D[4]}"/>')
    s+='<path d="M600 640h70m-16-14 17 14-17 14"/></g>'
    svg(name,s)
margins("margins-light","#fffdf6","#cfdcec","#f0a3a3","#eae4d4","#d3ad82","#8d99b5","#fdeea0")
margins("margins-dark","#17181c","#2a2e38","#7c3a40","#0c0d10","#4a372a","#6c7487","#3b361c")

def heart(s,a,b,c): # folded paper: two halves and a crease
    return f'<path fill="{a}" d="M0 40C-58 4-46-38-20-38-7-38 0-27 0-20z"/><path fill="{b}" d="M0 40C58 4 46-38 20-38 7-38 0-27 0-20z"/><path fill="{c}" d="M0-20L0 40 9-13z"/>'
def hearts(name,stops,tones,dot):
    rng=random.Random(11); s=f'<path fill="url(#g)" d="M0 0h{W}v{W}H0z"/>'
    for i,(x,y) in enumerate(scatter(rng,150,16)):
        a,b,c=tones[rng.randrange(len(tones))]
        s+=at(x,y,rng.uniform(-24,24),rng.choice([.55,.8,1.05,1.3]),heart(1,a,b,c))
        s+=f'<circle cx="{r1(x+75)}" cy="{r1(y+rng.uniform(-30,30))}" r="{rng.choice([3,4,6])}" fill="{dot}"/>'
    svg(name,s,grad("g",stops))
hearts("paper-hearts-light",[(0,"#fff1f4"),(1,"#ffe0ea")],[("#ffb3c7","#ff9ab5","#f5809f"),("#ffd0dc","#ffbccd","#f7a3ba"),("#ff8fab","#f97795","#e9607f"),("#ffc9b5","#ffb59b","#f49f82")],"#ffb3c7")
hearts("paper-hearts-dark",[(0,"#2a0b1b"),(1,"#1a0713")],[("#6d1c3e","#581531","#420e24"),("#4f1530","#401026","#300b1c"),("#8c2650","#741e42","#5a1531"),("#5f2430","#4d1c27","#3a141d")],"#6d1c3e")

def court(name,planks,paint,line,seam):
    rng=random.Random(2); s=bg(planks[0]); y=0
    for row in range(0,32):
        x=-rng.randrange(0,220)
        while x<W:
            w=rng.randrange(170,330); s+=f'<path fill="{rng.choice(planks)}" d="M{x} {row*32}h{w}v32h-{w}z"/>'; x+=w
    s+=f'<path d="'+"".join(f"M0 {i*32}H{W}" for i in range(33))+f'" stroke="{seam}" stroke-width="1"/>'
    s+=f'<g fill="{paint}"><path d="M40 428h176v168H40zM808 428h176v168H808z"/><circle cx="512" cy="512" r="84"/></g>'
    s+=f'<g fill="none" stroke="{line}" stroke-width="5"><path d="M40 252H984V772H40zM512 252V772M40 428h176v168H40M984 428H808v168h176M40 296h70a216 216 0 0 1 0 432H40M984 296h-70a216 216 0 0 0 0 432h70"/><circle cx="512" cy="512" r="84"/><circle cx="512" cy="512" r="30"/><path d="M216 446a66 66 0 0 1 0 132M808 446a66 66 0 0 0 0 132M84 484v56M940 484v56"/><path d="M216 446a66 66 0 0 0 0 132M808 446a66 66 0 0 1 0 132" stroke-dasharray="14 12"/><circle cx="100" cy="512" r="13"/><circle cx="924" cy="512" r="13"/></g>'
    svg(name,s)
court("full-court-light",["#f3d3a4","#f0cd9b","#f5d8ad","#edc792"],"#e98a5b","#fffaf0","#e2ba84")
court("full-court-dark",["#1b2030","#1d2334","#191e2d","#20263a"],"#3a2a55","#8f7ad6","#161a27")

def plan(name,a,b,chalk,o,x):
    s="".join(f'<path fill="{a if i%2 else b}" d="M{i*128} 0h128v{W}H{i*128}z"/>' for i in range(8))
    s+=f'<g fill="none" stroke="{chalk}" stroke-width="5" stroke-linecap="round"><path d="M36 210H988V814H36zM512 210V814M36 360h140v304H36M988 360H848v304h140M36 444h56v136H36M988 444h-56v136h56M176 452a78 78 0 0 1 0 120M848 452a78 78 0 0 0 0 120"/><circle cx="512" cy="512" r="96"/></g>'
    def O(px,py): return f'<circle cx="{px}" cy="{py}" r="20"/>'
    def X(px,py): return f'<path d="M{px-17} {py-17}l34 34M{px+17} {py-17}l-34 34"/>'
    s+=f'<g fill="none" stroke="{o}" stroke-width="7" stroke-linecap="round">'+"".join(O(*p) for p in[(262,300),(250,512),(262,724),(400,400),(400,640),(600,300),(620,700)])+"</g>"
    s+=f'<g fill="none" stroke="{x}" stroke-width="7" stroke-linecap="round">'+"".join(X(*p) for p in[(880,290),(740,440),(740,600),(760,740),(560,420),(570,610)])+"</g>"
    s+=f'<g fill="none" stroke="{chalk}" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"><path stroke-dasharray="16 14" d="M430 388C520 330 540 300 572 300M632 292C720 236 800 300 824 398M428 652C480 720 530 726 590 706M650 690C720 670 780 620 826 566"/><path d="M806 384l20 18 12-24M810 584l18-20-26-4M556 288l18 12-18 12M572 698l20 8-14 16"/></g>'
    svg(name,s)
plan("game-plan-light","#a9dfae","#b7e6ba","#f7fff5","#2f8f5b","#e0684b")
plan("game-plan-dark","#11261d","#142c22","#4d7a66","#5fc795","#d9775f")

def cloud(x,y,s,c,shade):
    parts=[(-120,0,52),(-60,-34,66),(18,-54,82),(96,-22,62),(146,6,44)]
    d=lambda dy:"".join(f'<circle cx="{px}" cy="{py+dy}" r="{r}"/>' for px,py,r in parts)+f'<rect x="-168" y="{-10+dy}" width="354" height="62" rx="31"/>'
    return at(x,y,0,s,f'<g fill="{shade}">{d(10)}</g><g fill="{c}">{d(0)}</g>')
def sky(name,stops,orb,halo,cl,stars,crater=None):
    rng=random.Random(8); s=f'<path fill="url(#g)" d="M0 0h{W}v{W}H0z"/>'
    if stars: s+=f'<g fill="{stars}">'+"".join(f'<circle cx="{rng.randrange(W)}" cy="{rng.randrange(760)}" r="{rng.choice([1.2,1.6,2.2,3])}" opacity="{rng.choice([.5,.7,1])}"/>' for _ in range(130))+"</g>"
    s+=f'<g fill="{halo}"><circle cx="700" cy="372" r="170" opacity=".25"/><circle cx="700" cy="372" r="126" opacity=".35"/></g><circle cx="700" cy="372" r="84" fill="{orb}"/>'
    if crater: s+=f'<g fill="{crater}"><circle cx="672" cy="350" r="16"/><circle cx="724" cy="392" r="22"/><circle cx="716" cy="334" r="9"/><circle cx="676" cy="408" r="10"/></g>'
    for x,y,k,i in[(210,300,.7,0),(880,250,.5,0),(470,190,.45,0),(860,520,.8,1),(330,520,.6,1),(80,640,1,1),(600,690,1,2),(960,760,1.2,2),(250,800,1.3,3),(720,900,1.5,3),(60,960,1.4,4),(460,1010,1.5,4),(980,1010,1.4,4)]:
        s+=cloud(x,y,k,*cl[i])
    svg(name,s,grad("g",stops))
sky("cloud-nine-light",[(0,"#8fd0ff"),(.55,"#c9e6ff"),(1,"#e9d3ee")],"#fff3b8","#fff6cf",[("#eaf6ff","#cfe8fb"),("#f4faff","#d6e9fa"),("#ffffff","#d3e2f7"),("#fdf1fa","#e2cfe9"),("#fbe3ee","#ecc8da")],None)
sky("cloud-nine-dark",[(0,"#0b1030"),(.6,"#1d1f55"),(1,"#3a2a63")],"#f3ecd2","#8f8fd8",[("#262b63","#1e2252"),("#2c2f6c","#22265a"),("#34356f","#292a5c"),("#3e3a78","#312e63"),("#4a4183","#3a346c")],"#dfe4ff","#ddd3b2")

def dunes(name,stops,sun,ring,layers,stars,plants):
    rng=random.Random(5); s=f'<path fill="url(#g)" d="M0 0h{W}v{W}H0z"/>'
    if stars: s+=f'<g fill="{stars}">'+"".join(f'<circle cx="{rng.randrange(W)}" cy="{rng.randrange(480)}" r="{rng.choice([1.2,1.8,2.6])}"/>' for _ in range(90))+"</g>"
    s+=f'<circle cx="380" cy="420" r="150" fill="{ring}" opacity=".35"/><circle cx="380" cy="420" r="104" fill="{sun}"/>'
    for i,(lit,dark) in enumerate(layers):
        base=470+i*105; ph=[.4,2.4,4.1,.9,3.2][i]; amp=46-i*3
        f=lambda x:base+amp*math.sin(x/W*2*math.pi*(.8+.12*i)+ph)+12*math.sin(x/97+i)
        pts=[(x,f(x)) for x in range(0,W+1,32)]
        s+=f'<path fill="{lit}" d="M0 {W}'+"".join(f"L{x} {r1(y)}" for x,y in pts)+f'V{W}z"/>'
        # the lee side falls away from each crest in shade
        for k in range(1,len(pts)-1):
            if pts[k][1]<=pts[k-1][1] and pts[k][1]<pts[k+1][1]:
                x,y=pts[k]; s+=f'<path fill="{dark}" d="M{x} {r1(y)}'+"".join(f"L{a} {r1(b)}" for a,b in pts[k:k+9])+f'C{x+190} {r1(y+110)} {x+60} {r1(y+140)} {x-70} {r1(y+230)}C{x+20} {r1(y+120)} {x+24} {r1(y+60)} {x} {r1(y)}z"/>'
    for x,y,k in[(170,650,.9),(820,600,.7),(620,820,1.3)]:
        s+=at(x,y,0,k,f'<g fill="none" stroke="{plants}" stroke-width="15" stroke-linecap="round" stroke-linejoin="round"><path d="M0 40V-60M0 6H-30V-26M0-10H28V-40"/></g>')
    svg(name,s,grad("g",stops))
dunes("dunes-light",[(0,"#ffd9c2"),(.5,"#ffeedd")],"#fff6e6","#fffaf0",[("#f9c9a8","#f0b690"),("#f5b68d","#eaa277"),("#efa377","#e28f63"),("#e79065","#d97d53"),("#dd8058","#cc6d47")],None,"#8fae84")
dunes("dunes-dark",[(0,"#140f2e"),(.5,"#3a1f4f")],"#f7d9b0","#9a6a9a",[("#4a2857","#3d2049"),("#43244f","#361c41"),("#3a1f47","#2e1839"),("#301a3e","#261431"),("#271535","#1e1029")],"#e9dcff","#1f3a3a")

def slice_(rind,pith,flesh):
    s=f'<circle r="50" fill="{rind}"/><circle r="44" fill="{pith}"/><g fill="{flesh}">'
    for i in range(9):
        a=i*40; p=lambda r,d:(r*math.cos(math.radians(a+d)),r*math.sin(math.radians(a+d)))
        (x0,y0),(x1,y1),(x2,y2)=p(7,20),p(39,3.5),p(39,36.5)
        s+=f'<path stroke="{flesh}" stroke-width="2" stroke-linejoin="round" d="M{r1(x0)} {r1(y0)}L{r1(x1)} {r1(y1)}A39 39 0 0 1 {r1(x2)} {r1(y2)}z"/>'
    return s+"</g>"
def citrus(name,paper,fr,leaf,vein,seed):
    rng=random.Random(21); s=bg(paper); last=-1
    for x,y in scatter(rng,172,14):
        k=rng.choice([i for i in range(len(fr)) if i!=last]); last=k; rot=rng.uniform(0,360); z=rng.choice([.8,1,1.18])
        s+=at(x,y,rot,z,f'<path fill="{leaf}" d="M44-10C70-46 96-34 100-12 84 8 62 10 44-10z"/><path d="M50-12L90-14" stroke="{vein}" stroke-width="2.5" stroke-linecap="round"/>'+slice_(*fr[k]))
        s+=f'<ellipse cx="{r1(x+88)}" cy="{r1(y+62)}" rx="5" ry="8" transform="rotate({r1(rot)} {r1(x+88)} {r1(y+62)})" fill="{seed}"/>'
    svg(name,s)
citrus("citrus-slices-light","#fff6e0",[("#ffa53d","#fff3d9","#ffc06b"),("#a8d24b","#f7fbe0","#cbe67f"),("#ff8f7d","#fff0e6","#ffb0a0"),("#ffd23f","#fffbe0","#ffe27a")],"#a9cf8e","#8bb870","#f0d9a4")
citrus("citrus-slices-dark","#12211b",[("#8a4a14","#33291a","#a8622a"),("#466022","#25301a","#5f7f33"),("#83382f","#33211d","#a04d41"),("#80631a","#332d18","#9c7d2c")],"#23442f","#32593f","#2b3a2a")

def p(id,name,lc,lr,dc,dr):
    L=lambda c,r,m:{"sent":{"kind":"screen","colors":c},"received":r,"background":{"kind":"none"},"art":f"{id}-{m}.svg"}
    return {"id":id,"name":name,"group":"art","light":L(lc,lr,"light"),"dark":L(dc,dr,"dark")}
P=[p("margins","Margins",["#c81e3a","#9f1239"],"#ece7da",["#fda4af","#fdba74"],"#2b2d34"),
p("paper-hearts","Paper hearts",["#db2777","#9d174d"],"#ffffff",["#fbcfe8","#f9a8d4"],"#3b1428"),
p("full-court","Full court",["#9a3412","#7c2d12"],"#fff8ec",["#ddd6fe","#c4b5fd"],"#2c3349"),
p("game-plan","Game plan",["#166534","#14532d"],"#ffffff",["#bbf7d0","#86efac"],"#20382d"),
p("cloud-nine","Cloud nine",["#0369a1","#1d4ed8","#6d28d9"],"#ffffff",["#bae6fd","#c7d2fe","#ddd6fe"],"#262a55"),
p("dunes","Dunes",["#be123c","#c2410c","#92400e"],"#fff7ee",["#fda4af","#fdba74","#fde68a"],"#3a2447"),
p("citrus-slices","Citrus slices",["#c2410c","#4d7c0f"],"#ffffff",["#fdba74","#bef264"],"#22382c")]
json.dump(P,open(f"{OUT}/presets.json","w"),indent=1)
