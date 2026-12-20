"""ZeroCollab crew. Build the editable rig with Blender 4.5 in background mode.
Pass the art directory and a fresh output directory after --. No add-ons.
Coordinates are in design units, x right, y down and d toward the camera.
"""
import bpy, math, sys, os
from math import sin, cos, sqrt, pi
from mathutils import Vector, Quaternion
from pathlib import Path
art, build, mode = sys.argv[sys.argv.index('--')+1:]
art, build = Path(art), Path(build)
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.engine='CYCLES'
scene.render.resolution_percentage=100
scene.render.film_transparent=True
scene.render.image_settings.file_format='PNG'
scene.render.image_settings.color_mode='RGBA'
scene.render.fps=24
scene.cycles.max_bounces=4
scene.cycles.use_denoising=True
scene.cycles.samples=16
scene.cycles.use_adaptive_sampling=True
scene.cycles.adaptive_threshold=.045
scene.view_settings.view_transform='Standard'
scene.frame_start=1
scene.frame_end=96
prefs=bpy.context.preferences.addons['cycles'].preferences
try:
    prefs.compute_device_type='OPTIX'
    prefs.refresh_devices()
    for device in prefs.devices: device.use=device.type=='OPTIX'
    if any(d.use for d in prefs.devices): scene.cycles.device='GPU'
except Exception: pass
bpy.context.preferences.filepaths.save_version=0
world=bpy.data.worlds.new('Indigo cyclorama')
world.use_nodes=True
world.node_tree.nodes['Background'].inputs['Color'].default_value=(.36,.36,.40,1)
world.node_tree.nodes['Background'].inputs['Strength'].default_value=.68
scene.world=world
def col(s):
    return tuple((int(s[j:j+2],16)/255)**2.2 for j in (0,2,4))+(1,)
def enamel(name, color, metal=.15, rough=.24, shine=.25, glow=0):
    m=bpy.data.materials.new(name)
    m.diffuse_color=col(color)
    m.use_nodes=True
    bs=m.node_tree.nodes.get('Principled BSDF')
    b=bs.inputs
    b['Base Color'].default_value=col(color)
    b['Metallic'].default_value=metal
    b['Roughness'].default_value=rough
    b['Coat Weight'].default_value=shine
    b['Coat Roughness'].default_value=.10
    if glow:
        b['Emission Color'].default_value=col(color)
        b['Emission Strength'].default_value=glow*.6
    return m
def dark_glass():
    m=enamel('Obsidian • vacuum visor','100d14',.06,.14,.10)
    node=m.node_tree.nodes['Principled BSDF']
    node.inputs['Specular IOR Level'].default_value=.05
    return m
black=enamel('Gasket • carbon','171620',.32,.29)
glass=dark_glass()
silver=enamel('Diamond cut titanium','cdc8c2',.94,.26)
dark=enamel('Black chrome','322c38',.87,.21)
ivory=enamel('Porcelain • warm ivory','f7efe5',.13,.195,.49)
white=enamel('Snow • white ceramic','f8f6f0',.11,.20,.48)
lilac=enamel('Moonstone • violet pearl','d8c9f7',.34,.22,.48)
mint=enamel('Astra • anodized teal','2cd8c2',.72,.21,.47)
violet=enamel('Neon • polished iris','844dd6',.67,.21,.45)
amber=enamel('Opus • solar orange','ff8814',.48,.20,.44)
gold=enamel('Opus • honey gold','ffb617',.54,.21,.54)
mintlight=enamel('Astra • light pipe','48ffe1',.12,.18,.4,1.55)
orchid=enamel('Neon • light pipe','dd55ff',.10,.19,.42,2.45)
lime=enamel('Opus • light pipe','ffb717',.18,.18,.36,2)
leds=[enamel('Astra • oval phosphor','4cffe1',0,.17,.3,2.2),
      enamel('Neon • star phosphor','ff7bfc',0,.21,.4,2.3),
      enamel('Opus • arc phosphor','ffb938',0,.18,.3,2.2)]
shells=[white,lilac,ivory]
paints=[mint,violet,amber]
lamps=[mintlight,orchid,lime]
names=['Astra','Neon','Opus']
centers=[(363,378),(1092,384),(1814,382)]
roots=[]
eyes=[]
parts=[]
def collection(name):
    c=bpy.data.collections.new(name)
    scene.collection.children.link(c)
    return c
def point(x,y,d):
    return Vector(((x-1086)/100,-d/100,(362-y)/100))
def link(obj,base,parent):
    group.objects.link(obj)
    if parent:
        obj.parent=parent
        obj.location=base-Vector(parent['rest_world'])
    else: obj.location=base
    obj['rest_world']=tuple(base)
    return obj
def pivot(label,x,y,d,parent):
    o=link(bpy.data.objects.new(label,None),point(x,y,d),parent)
    o.empty_display_type='CIRCLE'
    o.empty_display_size=.35
    return o
def make(label,verts,faces,m,parent=None,origin=None,bevel=0):
    mesh=bpy.data.meshes.new(label)
    center=origin if origin is not None else sum(verts,Vector())/len(verts)
    mesh.from_pydata([v-center for v in verts],[],faces)
    mesh.update()
    mesh.shade_smooth()
    obj=link(bpy.data.objects.new(label,mesh),center,parent or root)
    obj.data.materials.append(m)
    if bevel:
        b=obj.modifiers.new('Milled edge','BEVEL')
        b.width=bevel/100
        b.segments=4
        b.limit_method='ANGLE'
        b.use_clamp_overlap=True
        b.harden_normals=True
        obj.modifiers.new('Area weighted normals','WEIGHTED_NORMAL')
    return obj
def power(x,e):
    return math.copysign(abs(x)**e,x)
def oval(x,y,w,h,n=2,rot=0,samples=112):
    pts=[]
    for k in range(samples):
        a=2*pi*k/samples
        u=w*power(cos(a),2/n)
        v=h*power(sin(a),2/n)
        pts.append((x+u*cos(rot)-v*sin(rot),y+v*cos(rot)+u*sin(rot)))
    return pts
def smooth(path,steps=8):
    out=[]
    for i,q in enumerate(path):
        p,r,s=path[i-1],path[(i+1)%len(path)],path[(i+2)%len(path)]
        for j in range(steps):
            t=j/steps
            out.append(tuple(.5*(2*b+(-a+c)*t+(2*a-5*b+4*c-d)*t*t+(-a+3*b-3*c+d)*t**3) for a,b,c,d in zip(p,q,r,s)))
    return out
def profile(name,path,x,y,rings,mat,lean=(0,0),parent=None):
    # Closed loft from rear cap to the central vertex of the front cap.
    n=len(path)
    area=sum(u*path[(k+1)%n][1]-v*path[(k+1)%n][0] for k,(u,v) in enumerate(path))
    if area<0:path=list(reversed(path))
    verts=[];faces=[]
    for j,(scale,d) in enumerate(rings):
        for k,(px,py) in enumerate(path):
            u=(px-x)*scale
            v=(py-y)*scale
            verts.append(point(x+u,y+v,d+u*lean[0]+v*lean[1]))
            if j:
                a=(j-1)*n+k
                b=(j-1)*n+(k+1)%n
                faces.append((a,a+n,b+n,b))
    faces.append(tuple(range(n)))
    faces.append(tuple(reversed(range(len(verts)-n,len(verts)))))
    return make(name,verts,faces,mat,parent)
def pod(name,x,y,d,w,h,z,mat,n=2.15,rot=0,parent=None,lean=(0,0)):
    rings=[(cos(a),d+z*sin(a)) for a in [-pi*.498+pi*.996*i/40 for i in range(41)]]
    return profile(name,oval(x,y,w,h,n,rot,80),x,y,rings,mat,lean,parent)
def cap(name,x,y,d,w,h,z,mat,rot=0,n=3,parent=None,lean=(0,0)):
    return profile(name,oval(x,y,w,h,n,rot,72),x,y,[(.84,d-z),(.96,d-z*.85),(1,d-z*.4),(1,d+z*.45),(.966,d+z*.82),(.89,d+z),(.5,d+z*1.06),(.04,d+z*1.1)],mat,lean,parent)
def drum(name,xyz,axis,r,length,mat,b=2,parent=None):
    v=point(*xyz)
    a=Vector((axis[0],-axis[2],-axis[1])).normalized()
    tangent=a.orthogonal().normalized()
    cross=a.cross(tangent)
    verts=[];faces=[]
    count=80 if r>=14 else 40
    for side in [-1,1]:
        for i in range(count):
            t=2*pi*i/count
            verts.append(v+(side*a*length/2+r*(cos(t)*tangent+sin(t)*cross))/100)
            if side==1:
                j=(i+1)%count
                faces.append((i,j,j+count,i+count))
    faces+=[tuple(reversed(range(count))),tuple(range(count,2*count))]
    return make(name,verts,faces,mat,parent,bevel=b)
def rod(name,a,b,r,mat,parent=None):
    axis=Vector(b)-Vector(a)
    return drum(name,(Vector(a)+Vector(b))*.5,axis,r,axis.length,mat,1.2,parent)
def bolt(x,y,d,scale=1):
    pod('Flush ferrule',x,y,d,16*scale,15*scale,5*scale,dark)
    pod('Stainless fastener',x,y,d+2,13*scale,12*scale,5*scale,silver)
    for a in [-.45,1.12]:
        cap('Torx recess',x,y,d+7*scale,7*scale,1.9*scale,.45*scale,black,a,2.7)
def ears(j,x,y):
    for side in [-1,1]:
        zdir=[.58,0,-.58][j]*-side
        size=[145,112,135][j]
        axis=Vector((side*sqrt(1-zdir*zdir),(.12 if j!=1 else .03),zdir)).normalized()
        start=Vector((x+side*[176,242,177][j],y+[37,13,39][j],zdir*268))
        if j==1: start[2]=45
        if zdir>0:start[0]+=side*39
        radius=size*(.91 if zdir<-.01 else 1)
        fac=[.94,.64,.92][j] if zdir<=0 else .59
        for layer,dist,rad,width,mat,bevel in [
            ('Isolator',14,1.025,48,black,9),
            ('Ceramic wheel',49,1,83,paints[j],16),
            ('Inner trim',84,.93,19,dark,5),
            ('Light ring',92,.905,16,lamps[j],5),
            ('Outer bevel',106,.85,30,paints[j],10),
            ('Inlay',121,.68,9,dark,3),
            ('Metal cap',127,.635,14,silver if j!=1 else violet,6),
            ('Spun face',134,.565,6,silver if j!=1 else orchid,2.8)]:
            drum(('L ' if side<0 else 'R ')+layer,start+axis*dist*fac,axis,radius*rad,width*fac,mat,bevel)
def rear(j,x,y):
    # Rear housing, segmented service port and heat vents are modeled on all sides.
    for dep,r,len_,m in [(-226,139,25,dark),(-241,130,28,paints[j]),(-257,116,10,shells[j]),(-264,85,8,black),(-269,77,9,paints[j]),(-275,56,6,dark)]:
        drum('Service hatch',(x,y,dep),(0,0,-1),r,len_,m,3)
    for k in range(-2,3):
        cap('Vent',x,y+k*14,-279,39-abs(k)*4,3,2,lamps[j],0,3)
    for k in range(8):
        a=pi*k*.25
        pod('Hatch screw',x+99*cos(a),y+99*sin(a),-263,6,6,4,silver)
def starpath(x,y,w,h):
    return [(x+w*power(cos(2*pi*i/96),2.9),y+h*power(sin(2*pi*i/96),2.9)) for i in range(96)]
def smile(x,y,d,w,h,parent):
    verts=[];faces=[]
    for i in range(65):
        t=(i-32)/32
        v=h*(t*t-.5)
        r=.08+11.7*(max(0,1-t*t)**.38)
        for k in range(16):
            a=pi*k/8
            dx=w*t-.5*t*r*cos(a)
            dy=v+r*cos(a)
            verts.append(point(x+dx-.08*dy,y+dy+.08*dx,d+.23*dx+r*sin(a)*.62))
            if i:
                s=(i-1)*16+k
                e=(i-1)*16+(k+1)%16
                faces.append((s,e,e+16,s+16))
    faces.append(tuple(reversed(range(16))))
    faces.append(tuple(range(64*16,65*16)))
    make('Solar lens',verts,faces,leds[2],parent)

def visor(j):
    cx,cy=[(456,370),(1092,396),(1755,380)][j]
    lean=[(-.351,-.005),(0,-.012),(.214,-.018)][j]
    path=[
    [(281,301),(292,269),(318,250),(370,233),(462,219),(534,218),(583,235),(609,272),(626,337),(632,407),(621,463),(596,493),(550,509),(475,522),(400,530),(345,518),(311,482),(292,410)],
    [(1092,226),(1160,230),(1220,244),(1273,267),(1304,304),(1320,362),(1315,446),(1288,493),(1231,522),(1201,536),(1177,562),(1165,568),(1141,557),(1091,556),(1039,557),(1010,568),(981,541),(964,529),(913,509),(881,488),(864,443),(862,380),(872,322),(897,282),(947,251),(1015,233)],
    [(1557,341),(1580,287),(1628,244),(1684,224),(1756,221),(1839,234),(1906,267),(1946,316),(1957,377),(1948,444),(1928,485),(1892,514),(1832,538),(1774,543),(1697,535),(1636,518),(1591,486),(1563,430)]][j]
    path=smooth(path)
    for mat,s,offset,label in [(shells[j],1.115,-24,'Crown surround'),(dark,1.042,-10,'Metal rim'),(black,1.012,-3,'Lens gasket'),(glass,1,0,'Visor')]:
        rings=[(.87,59),(.97,127),(1,181),(.995,194),(.974,209),(.926,221),(.85,234),(.69,252),(.52,265),(.36,275),(.18,281),(.035,283)]
        if mat!=glass:
            rings=[(.82,50),(.962,118),(1,175),(.987,197),(.95,211),(.85,220),(.7,230),(.48,240),(.03,250)]
        profile(label,path,cx,cy,[(k*s,d+offset) for k,d in rings],mat,lean)
    positions=[[(436,393,27,51),(572,376,21,46)],[(1004,391,48,56),(1180,391,47,56)],[(1640,391,46,47),(1820,402,55,49)]][j]
    roots_eyes=[]
    for k,(u,v,w,h) in enumerate(positions):
        depth=286+lean[0]*(u-cx)-.00091*(u-cx)**2
        carrier=pivot('Eye '+('L' if k==0 else 'R')+' • blink / gaze',u,v,depth,root)
        roots_eyes.append(carrier)
        if j==0: pod('Jade lens',u,v,depth,w,h,7,leds[j],2.35,-.105,carrier,(lean[0]-.0018*(u-cx),0))
        elif j==1:
            profile('Star lens',starpath(u,v,w,h),u,v,[(.92,-5+depth),(1,depth),(.95,depth+2),(.4,depth+5),(.01,depth+6)],leds[j],(-.0018*(u-cx),0),carrier)
        else:
            smile(u,v,depth,w,h*.77,carrier)
        l=bpy.data.lights.new('Phosphor haze','POINT')
        l.energy=[1.4,1.05,1.4][j];l.shadow_soft_size=.53
        l.color=col(['22ffcb','c21eff','ff870b'][j])[:3]
        link(bpy.data.objects.new('Eye reflection',l),point(u,v,depth+41),carrier)
    eyes.append(roots_eyes)
def trim(j):
    mech=[]
    if j==0:
        ant=pivot('Antenna • spring',158,214,161,root);mech.append(ant)
        for size,m,d in [(56,black,138),(50,mint,159),(40,mintlight,170),(28,silver,182)]:
            pod('Swivel socket',166,224,d,size,size*.60,19,m,2,-.48,lean=(.68,.68))
        rod('Telescopic stem',(157,216,180),(131,79,226),16,silver,ant)
        rod('Signal collar',(139,124,210),(137,110,216),20,dark,ant)
        pod('Beacon',134,82,224,46,46,46,mintlight,2,0,ant)
        cap('Forehead slot',461,161,148,73,17,18,black,-.01,3,lean=(-.23,1.03))
        cap('Charge sensor',459,162,171,49,6,4,mintlight,-.01,3,lean=(-.23,1.03))
        bolt(267,236,211)
        bolt(319,550,202)
        for i in range(3):
            cap('Teal grille',474+33*i,583-6*i,170-i*13,7.6,26,4,mint,.32,2.7,lean=(-.35,-.64))
    elif j==1:
        for sign in [-1,1]:
            lx=1092+sign*205
            ear=pivot('Ear swivel '+str(sign),lx,203,0,root)
            mech.append(ear)
            points=[(1092+sign*a,b) for a,b in [(70,145),(166,73),(245,43),(277,52),(298,118),(300,211),(275,288),(190,247)]]
            for label,s,d,m in [('Auricle',1,47,violet),('Inner ear',.86,70,dark),('Violet channel',.75,87,violet),('Earlight',.57,100,orchid)]:
                profile(label,smooth(points),lx,155,[(s*.7,d-129),(s*.96,d-80),(s,d-23),(s*.96,d),(s*.8,d+14),(s*.24,d+24)],m,(0,.24),ear)
            for x,y,d in [(175,230,157),(207,249,140)]: bolt(1092+sign*x,y,d,.77)
            for i in range(3):
                u=1092+sign*(157+21*i)
                cap('Spectrum grille',u,563-10*i,150-4*i,6,14,3,orchid,sign*-.43,2.55,lean=(sign*-.42,-.61))
        for x,y,d,w,h,m in [(1092,192,189,91,17,black),(1092,193,205,48,4,orchid),(1092,620,128,71,20,violet),(1092,625,142,62,15,black)]:
            cap('Temple socket',x,y,d,w,h,9,m,0,3,lean=(0,1 if y<250 else -1))
        for i in range(3):cap('Chin vent',1092,616+i*11,153-11*i,46+i*3,2,2,orchid if i==2 else violet)
    else:
        sun=pivot('Solar crest',1815,382,-28,root);mech.append(sun)
        for a in [-1.035,-.515,0,.523,1.052]:
            x=1817+sin(a)*247
            y=383-cos(a)*243
            path=[]
            for u,v in [(-87,30),(-54,-52),(-19,-113),(0,-121),(24,-106),(73,-19),(80,36),(5,62)]:
                path.append((x+u*cos(a)-v*sin(a),y+v*cos(a)+u*sin(a)))
            profile('Sun flare',smooth(path),x,y,[(.54,-117),(.96,-71),(1,-32),(.965,15),(.81,58),(.065,90)],gold,parent=sun)
        cap('Crown switch',1777,149,134,70,21,13,amber,-.125,2.6,lean=(.12,1.05))
        for x,y,d in [(1942,254,190),(1943,532,183)]:bolt(x,y,d,.91)
        for i in range(3):
            cap('Orange grille',1845+31*i,612-7*i,149-9*i,6.5,20,5,amber,.55,2.4,lean=(-.35,-.72))
        for n,m,dep in [(40,amber,146),(33,gold,157),(23,lime,169)]:
            pod('Status jewel',1715,598,dep,n,n*.78,11,m,2,.6,lean=(.15,-.66))
    parts.append(mech)
for j,name in enumerate(names):
    group=collection('0%d  /  '%(j+1)+name)
    x,y=centers[j]
    root=pivot(name+'  /  Head',x,y,0,None)
    roots.append(root)
    root.empty_display_size=2.9
    root['role']=['Codex  /  GPT-6.3 Astra','Gemini  /  4 Neon','Claude  /  Opus 5.5'][j]
    width,height,n=[(288,274,2.4),(278,274,2.44),(281,278,2.18)][j]
    pod('Helmet',x,y,0,width,height,248,shells[j],n,-.078 if j==0 else .04 if j==2 else 0)
    pod('Equator seal',x,y,-33,width+1,height,35,paints[j],n,-.078 if j==0 else .04 if j==2 else 0)
    ears(j,x,y)
    rear(j,x,y)
    visor(j)
    trim(j)
group=collection('04  /  Studio')
camera=bpy.data.cameras.new('Portrait  /  3-up')
camera.type='ORTHO'
camera.ortho_scale=21.72
cam=bpy.data.objects.new('Reference lens',camera)
group.objects.link(cam)
cam.location=(0,-42,0)
cam.rotation_euler=(pi/2,0,0)
scene.camera=cam
def softbox(label,xyz,target,power,w,h,color):
    lamp=bpy.data.lights.new(label,'AREA')
    lamp.energy=power*.52
    lamp.color=col(color)[:3]
    lamp.shape='RECTANGLE'
    lamp.size=w
    lamp.size_y=h
    obj=bpy.data.objects.new(label,lamp)
    group.objects.link(obj)
    obj.location=xyz
    obj.rotation_euler=(Vector(target)-Vector(xyz)).to_track_quat('-Z','Y').to_euler()
softbox('Key',(-9,-7,12),(-3,0,0),1500,7,4,'fff1ea')
softbox('Window',(6,-8,11),(3,0,0),1150,5,3,'fffaff')
softbox('Fill',(14,-4,1),(4,0,0),650,3,8,'fff0ed')
softbox('Edge',(-14,-1,3),(-5,0,0),660,2,7,'d0ecff')
softbox('Crown rim',(0,4,7),(0,0,0),2150,19,3,'eee6ff')
softbox('Bounce',(0,-6,-5),(0,0,0),410,20,3,'ffe5d7')

def render(name,size=500,samples=8):
    scene.render.resolution_x=size*3
    scene.render.resolution_y=size
    scene.cycles.samples=samples
    scene.render.filepath=str(build/(name+'.png'))
    bpy.ops.render.render(write_still=True)
if mode=='study':
    render('sculpt',540,14)

bpy.context.view_layer.update()
rest=bpy.context.evaluated_depsgraph_get()
def seat(piece,on,gap):
    # Conform the parts to the doubly-curved shell before animating.
    below=on.evaluated_get(rest)
    local=below.matrix_world.inverted()
    basis=piece.matrix_world
    inverse=basis.inverted()
    def depth(v):
        q=local@(Vector((v.x,-10,v.z)))
        ok,hit,_,_=below.ray_cast(q,Vector((0,1,0)))
        if ok: return (below.matrix_world@hit).y
    anchor=depth(basis.translation)
    if anchor is None:return
    center=piece.matrix_world.translation.copy()
    for vertex in piece.data.vertices:
        world=basis@vertex.co
        surf=depth(world)
        if surf is None:surf=anchor
        world.y=surf-gap+(world.y-center.y)*(.08 if "lens" in piece.name else .33)
        vertex.co=inverse@world
    piece.data.update()

for head in roots:
    lens=next(o for o in head.children if o.name.startswith('Visor'))
    case=next(o for o in head.children if o.name.startswith('Helmet'))
    for part in head.children_recursive:
        if part.name.startswith(('Solar lens','Star lens','Jade lens')):
            seat(part,lens,.029)
        if part.name.startswith(('Teal grille','Orange grille','Spectrum grille')):
            seat(part,case,.014)
        if part.name.startswith(('Flush ferrule','Stainless fastener','Torx recess')):
            seat(part,case,.016 if part.name.startswith('Stainless') else .036 if part.name.startswith('Torx') else .007)

# Rest-space paint is applied to the individual modeled components. No planes.
# The shell, screen, pods and back retain their own PBR materials underneath.
artwork=bpy.data.images.load(str(art.parent/'src'/'studio'/'crew.png'))
artwork.pack()
artwork.name='Crew / original colour keys'
for part in list(scene.objects):
    if part.type!='MESH':continue
    mesh=part.data
    uv=mesh.uv_layers.new(name='Enamel')
    weight=mesh.attributes.new('Ink','FLOAT','POINT')
    pts=[]
    for v in mesh.vertices:
        xyz=part.matrix_world@v.co
        pts.append((.5+xyz.x/21.72,.5+xyz.z/7.24))
        facing=-v.normal.y
        weight.data[v.index].value=max(0.,min(1.,(facing+.045)/.25))*max(0.,min(1.,(1.12-xyz.y)/.45))
    for loop in mesh.loops:
        uv.data[loop.index].uv=pts[loop.vertex_index]
def paint(m,fac):
    tree=m.node_tree
    nodes=tree.nodes
    out=nodes.get('Material Output')
    base=nodes.get('Principled BSDF')
    def attach(a,b):tree.links.new(a,b)
    def node(typ,x,y):
        n=nodes.new(typ);n.location=(x,y);return n
    uv=node('ShaderNodeTexCoord',-1540,430)
    plate=node('ShaderNodeTexImage',-940,620)
    plate.image=artwork
    plate.extension='CLIP'
    attach(uv.outputs['UV'],plate.inputs['Vector'])
    emitter=node('ShaderNodeEmission',-310,520)
    attach(plate.outputs['Color'],emitter.inputs[0])
    attr=node('ShaderNodeAttribute',-980,257)
    attr.attribute_name='Ink'
    def mul(a,b,x,y):
        tmp=node('ShaderNodeMath',x,y);tmp.operation='MULTIPLY'
        attach(a,tmp.inputs[0])
        if type(b)==float: tmp.inputs[1].default_value=b
        else:attach(b,tmp.inputs[1])
        return tmp.outputs[0]
    visibility=mul(attr.outputs['Fac'],plate.outputs[1],-736,214)
    if m==glass:
        # Separate luminous lenses. No fixed painted pupils behind the moving eyes.
        for i,(x,y,r) in enumerate([(436,393,57),(572,376,51),(1004,391,61),(1180,391,61),(1640,391,55),(1820,402,63)]):
            dist=node('ShaderNodeVectorMath',-1500,-i*275)
            dist.operation='DISTANCE'
            attach(uv.outputs['UV'],dist.inputs[0])
            dist.inputs[1].default_value=(x/2172,1-y/724,0)
            dist.operation='SUBTRACT'
            sc=node('ShaderNodeVectorMath',-1290,-i*275)
            sc.operation='MULTIPLY'
            attach(dist.outputs[0],sc.inputs[0])
            sc.inputs[1].default_value=(2172*(1.6 if i<2 else 1),724*(1.22 if i>3 else 1),0)
            length=node('ShaderNodeVectorMath',-1080,-i*275);length.operation='LENGTH'
            attach(sc.outputs[0],length.inputs[0])
            cut=node('ShaderNodeMapRange',-860,-i*275)
            attach(length.outputs['Value'],cut.inputs[0])
            cut.inputs[1].default_value=r-1
            cut.inputs[2].default_value=r+21
            visibility=mul(visibility,cut.outputs[0],-625,-i*250)
    gain=mul(visibility,fac,-385,235)
    gain.node.label='Illustrated finish'
    mix=node('ShaderNodeMixShader',300,430)
    attach(gain,mix.inputs[0])
    attach(base.outputs[0],mix.inputs[1])
    attach(emitter.outputs[0],mix.inputs[2])
    attach(mix.outputs[0],out.inputs[0])
    out.location=(525,430)
    base.location=(-90,130)
for mat in list(bpy.data.materials):
    if mat.use_nodes and mat.node_tree.nodes.get('Principled BSDF'):
        if mat not in leds: paint(mat,.928 if mat in shells or mat==glass else .875)
scene.cycles.use_denoising=True
for light in [light for light in bpy.data.lights if light.name.startswith('Phosphor')]:
    light.energy*=1.25
# Bloom is calculated in scene-linear light before alpha encoding.
scene.use_nodes=True
com=scene.node_tree
com.nodes.clear()
rl=com.nodes.new('CompositorNodeRLayers')
g=com.nodes.new('CompositorNodeGlare')
g.glare_type='FOG_GLOW'
g.quality='HIGH'
g.inputs['Threshold'].default_value=1.08
g.inputs['Strength'].default_value=.88
g.inputs['Size'].default_value=.26
target=com.nodes.new('CompositorNodeComposite')
com.links.new(rl.outputs['Image'],g.inputs[0])
com.links.new(g.outputs[0],target.inputs[0])
rl.location=(-400,0)
target.location=(235,0)
for m,s in zip(leds,[1.48,1.5,1.55]):
    m.node_tree.nodes.get('Principled BSDF').inputs['Emission Strength'].default_value=s

# All three independent clips begin/end on the same pose for UI switching.
for i,title in [(1,'Ready'),(33,'Thinking'),(65,'Handoff')]:
    scene.timeline_markers.new(title,frame=i)
def key(obj,attr,value,t):
    setattr(obj,attr,value)
    obj.keyframe_insert(data_path=attr,frame=t)
for j,head in enumerate(roots):
    rest_pos=Vector(head['rest_world'])+Vector(((j-1)*.61,0,0))
    sign=[1,-1,-1][j]
    for t in range(1,97):
        clip=(t-1)//32
        n=(t-1)%32
        a=2*pi*n/32
        swell=sin(a*.5)**2
        if clip==0:
            pitch=1.2*sin(a); yaw=2.6*sin(a)*sign
            roll=-1.7*swell*sign
            lift=.044*swell
            twist=3.0*sin(a)
        elif clip==1:
            pitch=-4.5*swell+1.55*sin(a*2)
            yaw=sign*(9*sin(a)*swell+1.5*swell)
            roll=sign*4.5*sin(a)*swell
            lift=.075*swell
            twist=6*sin(a*2)*swell
        else:
            pitch=8.0*sin(1.65*a)*swell
            yaw=sign*8*swell
            roll=sign*4*sin(a)
            lift=.11*swell
            twist=7*sin(2*a)*swell
        key(head,'rotation_euler',tuple(math.radians(q) for q in (pitch,roll,yaw)),t)
        key(head,'location',rest_pos+Vector((.025*sin(a),0,lift)),t)
        for k,control in enumerate(parts[j]):
            key(control,'rotation_euler',(0,math.radians(twist*(1 if k==0 else -.7)),math.radians(twist*.22)),t)
        for i,eye in enumerate(eyes[j]):
            blink=(n-[16,11,20][j]) if clip==0 else (n-15 if clip==2 else 99)
            eyelid=1-.91*math.exp(-.5*(blink/1.23)**2)
            key(eye,'location',Vector(eye['rest_world'])-Vector(head['rest_world'])+Vector((0,-.12*(1-eyelid),0)),t)
            key(eye,'scale',(1+.04*(1-eyelid),1,eyelid),t)
            key(eye,'rotation_euler',(0,math.radians(twist*.65) if j==1 else 0,0),t)

camera.ortho_scale=23.55
def prepare():
    scene.frame_set(1)
    scene.render.resolution_x=2172
    scene.render.resolution_y=724
    scene.cycles.samples=48
    scene.render.filepath='//crew-'
    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type=='VIEW_3D':
                space=area.spaces.active
                space.overlay.show_overlays=False
                space.region_3d.view_perspective='CAMERA'
                space.region_3d.view_camera_zoom=11
                space.shading.color_type='MATERIAL'
    for obj in bpy.data.objects:obj.select_set(False)
    bpy.context.view_layer.objects.active=roots[1]
    scene['workflow']='01–32 Ready   /   33–64 Thinking   /   65–96 Handoff. Select head pivots to pose. Render with Cycles.'
    scene['source']='UV enamel, painted from the three original concept portraits; glass, shells, ears, emitters and mechanical assemblies modeled separately.'
    bpy.ops.wm.save_as_mainfile(filepath=str(build/'ZeroCollab Crew.blend'),compress=True)
if mode=='check':
    for t in [1,15,43,78]:
        scene.frame_set(t)
        render('pose'+str(t),488 if t==1 else 388,14)
if mode=='final':
    prepare()
    render('crew-portrait',782,56)
    for t in range(1,97):
        scene.frame_set(t)
        render('sprite-%03d'%t,224,12)

if mode=='survey':
    for r in roots: r.rotation_euler.z=math.radians(74)
    render('side',430,10)
    for r in roots:r.rotation_euler.z=math.radians(-94)
    render('side2',460,10)

if mode in {'pack','final'}:
    # Pack unmodified Cycles PNG streams, in display order, for include_bytes!.
    import concurrent.futures,struct
    def frame(t):
        data=(build/('sprite-%03d.png'%t)).read_bytes()
        assert data.startswith(b'\x89PNG') and struct.unpack('>II',data[16:24])==(672,224)
        return struct.pack('<I',len(data))+data
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        payload=b'ZC96'+b''.join(pool.map(frame,range(1,97)))
    with (build/'crew.motion').open('xb',buffering=1048576) as stream:
        stream.write(payload)
