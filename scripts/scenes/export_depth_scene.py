
import bpy,numpy as np,math,json,time,pathlib,sys,struct,zlib,hashlib,argparse
args=argparse.ArgumentParser(description="Offline ATDP1 authoring from an opened perspective Blender scene")
args.add_argument("--out",required=True,type=pathlib.Path,help="Destination directory for raw exports and report")
args.add_argument("--base-pack",required=True,type=pathlib.Path,help="Exact .atmos package whose ordered visual layer/mask bytes bind this map")
args.add_argument("--reference",type=pathlib.Path,help="Optional camera metadata JSON or ATDP1 map; asserts calibration, reports depth comparison")
args.add_argument("--semantic-map",type=pathlib.Path,help="Optional explicit JSON author semantic remapping rules")
args.add_argument("--width",type=int,default=960);args.add_argument("--height",type=int,default=540)
args.add_argument("--threads",type=int,default=2,choices=[1,2,3,4])
cfg=args.parse_args(sys.argv[sys.argv.index("--")+1:] if "--" in sys.argv else [])
W,H=cfg.width,cfg.height
assert 2<=W<=3840 and 2<=H<=2160 and W*9==H*16, "ATDP1 requires bounded 16:9 raster"
s=bpy.context.scene;v=bpy.context.view_layer
name=pathlib.Path(bpy.data.filepath).stem
out=cfg.out.resolve();out.mkdir(parents=True,exist_ok=False)
base=cfg.base_pack.read_bytes()
assert len(base)>=10 and zlib.crc32(base[4:])==struct.unpack_from("<I",base)[0], "base pack CRC"
end=base.index(b"\n",4)
manifest=json.loads(base[4:end])
assert manifest["format"] in (1,2,3,4,5), "unsupported package format"
lengths=manifest["lengths"]
assert len(lengths)==len(manifest["layers"])+len(manifest.get("masks",[]))
assert all(isinstance(x,int) and x>0 for x in lengths)
visual=base[end+1:end+1+sum(lengths)]
assert len(visual)==sum(lengths)
geometry_crc=zlib.crc32(visual)
base_sha=hashlib.sha256(base).hexdigest()
s.render.engine='CYCLES';s.cycles.device='CPU'
s.render.compositor_device='CPU';s.render.compositor_denoise_device='CPU'
s.render.threads_mode='FIXED';s.render.threads=cfg.threads
s.render.resolution_x=W;s.render.resolution_y=H;s.render.resolution_percentage=100
s.render.use_border=False;s.render.use_crop_to_border=False;s.render.film_transparent=False
s.render.use_persistent_data=False;s.render.use_compositing=True
s.cycles.samples=1;s.cycles.use_adaptive_sampling=False;s.cycles.use_denoising=False
# Only first-hit passes are consumed. Keep original shaders, geometry and transparency;
# no secondary bounce is needed for depth/index/position/normal.
s.cycles.max_bounces=1;s.cycles.diffuse_bounces=0;s.cycles.glossy_bounces=0
s.cycles.transmission_bounces=0;s.cycles.volume_bounces=0
s.cycles.transparent_max_bounces=8
s.cycles.use_auto_tile=True;s.cycles.tile_size=256
v.use_pass_z=True;v.use_pass_normal=True;v.use_pass_position=True;v.use_pass_object_index=True
# Semantics are authored positive object pass indices:
# 0 unknown,1 vegetation,2 ground,3 building,4 water,5 rock,6 uncertain/glass.
# Optional explicit mapping, e.g. exact object name / prefix from author metadata.
if cfg.semantic_map:
 rules=json.loads(cfg.semantic_map.read_text(encoding="utf-8"))
 assert isinstance(rules,list)
 for rule in rules:
  assert set(rule) in ({"name","class"},{"prefix","class"}) and isinstance(rule["class"],int) and 0<=rule["class"]<=6
  for ob in s.objects:
   if ("name" in rule and ob.name==rule["name"]) or ("prefix" in rule and ob.name.startswith(rule["prefix"])):
    ob.pass_index=rule["class"]
names=['Depth','Normal','Position','Object Index']
t=bpy.data.node_groups.new('depth_export','CompositorNodeTree');s.compositing_node_group=t
r=t.nodes.new('CompositorNodeRLayers');r.layer=v.name
for key in names:
 f=t.nodes.new('CompositorNodeOutputFile');f.directory=str(out);f.file_name=key.replace(' ','_')+'_'
 f.format.media_type='IMAGE';f.file_output_items.new('RGBA','Image');f.format.file_format='OPEN_EXR'
 f.format.color_mode='RGBA';f.format.color_depth='32';f.save_as_render=False
 t.links.new(r.outputs[key],f.inputs[0])
t.interface.new_socket(name='Image',in_out='OUTPUT',socket_type='NodeSocketColor')
o=t.nodes.new('NodeGroupOutput');t.links.new(r.outputs['Image'],o.inputs['Image'])
assert s.camera is not None and s.camera.data.type=="PERSP", "perspective camera only"
assert abs(s.render.pixel_aspect_x-s.render.pixel_aspect_y)<1.e-6, "square pixels only"
assert not s.camera.data.dof.use_dof, "depth of field must be disabled for pixel registration"
camera=np.array(s.camera.matrix_world,dtype=np.float64)
assert np.max(np.abs(camera[:3,:3].T@camera[:3,:3]-np.eye(3)))<.002 and np.linalg.det(camera[:3,:3])>0.995
frame=np.array([tuple(x) for x in s.camera.data.view_frame(scene=s)],dtype=np.float64)
assert np.all(frame[:,2]<0)
norm=frame[:,:2]/(-frame[:,2:3])
left,right=norm[:,0].min(),norm[:,0].max()
bottom,top=norm[:,1].min(),norm[:,1].max()
fx=W/(right-left);fy=H/(top-bottom);cx=-left*fx;cy=top*fy
assert .1*W<=fx<=10*W and .1*H<=fy<=10*H and 0<=cx<=W and 0<=cy<=H
ref_codes=None
if cfg.reference:
 if cfg.reference.suffix.lower()==".atdp":
  ref=cfg.reference.read_bytes()
  magic,rw,rh,_,crc=struct.unpack_from("<8s4I",ref)
  assert magic==b"ATDP\x01\0\0\0" and len(ref)==96+rw*rh*3 and zlib.crc32(ref[24:])==crc
  near_ref,far_ref,rfx,rfy,rcx,rcy,*rcam=struct.unpack_from("<18f",ref,24)
  assert (rw,rh)==(W,H) and abs(near_ref-.05)<1e-6 and far_ref==100000.
  assert np.allclose([fx,fy,cx,cy],[rfx,rfy,rcx,rcy],rtol=0,atol=.002)
  assert np.max(np.abs(camera[:3]-np.array(rcam).reshape(3,4)))<1e-5
  ref_codes=np.frombuffer(ref,dtype="<u2",offset=96,count=W*H).reshape(H,W)
 else:
  reference=json.loads(cfg.reference.read_text(encoding="utf-8"))
  assert np.max(np.abs(camera-np.array(reference["camera_matrix"])))<1e-6
  assert abs(s.camera.data.lens-reference["camera_lens" if "camera_lens" in reference else "lens"])<1e-6
  if "intrinsics" in reference:
   assert np.allclose([fx,fy,cx,cy],reference["intrinsics"],rtol=0,atol=.002)
 print("REFERENCE camera verified",flush=True)
start=time.monotonic();print('BEGIN',name,'CPU',s.render.threads,'samples',s.cycles.samples,flush=True)
bpy.ops.render.render()
def read(key):
 path=out/(key.replace(' ','_')+'_Image.exr')
 im=bpy.data.images.load(str(path),check_existing=False)
 a=np.empty(len(im.pixels),np.float32);im.pixels.foreach_get(a);bpy.data.images.remove(im)
 return np.ascontiguousarray(a.reshape(H,W,4)[::-1])
dep=read('Depth')[:,:,0];normal=read('Normal')[:,:,:3];pos=read('Position')[:,:,:3]
ids=np.rint(read('Object Index')[:,:,0]).astype(np.int16)
valid=(dep<1e8)&(dep>0)&(np.linalg.norm(normal,axis=2)>.4)&np.isfinite(dep)
sem=np.where((ids>=0)&(ids<=6),ids,0).astype(np.uint8);sem[~valid]=0
q=np.clip(np.rint(np.log(np.maximum(dep,.05)/.05)/math.log(100000/.05)*65534),0,65534).astype('<u2')
q[~valid]=65535
# Confirm data-pass axial camera depth and reprojection against actual world Position.
cam=(pos-camera[:3,3])@camera[:3,:3];z=-cam[:,:,2]
good=valid&(np.abs(z-dep)<np.maximum(.02,dep*.02))&(z>0)
Y,X=np.indices((H,W),dtype=np.float64)
x=cam[:,:,0]/np.maximum(z,1e-8)*fx+cx
y=-cam[:,:,1]/np.maximum(z,1e-8)*fy+cy
err=np.hypot(x-X-.5,y-Y-.5)
near,far=.05,100000.
payload=struct.pack('<18f',near,far,fx,fy,cx,cy,*camera[:3].ravel())+q.tobytes()+sem.tobytes()
header=struct.pack('<8s4I',b'ATDP\x01\0\0\0',W,H,geometry_crc,zlib.crc32(payload))
blob=header+payload
(out/'depth.r16').write_bytes(q.tobytes());(out/'semantic.r8').write_bytes(sem.tobytes())
(out/(name+'.atdp')).write_bytes(blob)
comparison={}
if ref_codes is not None:
 oldvalid=ref_codes<65535;common=valid&oldvalid
 comparison["reference_valid_iou"]=float(common.sum()/max((valid|oldvalid).sum(),1))
 comparison["reference_common_code_delta_p50_p95_p99"]=np.quantile(np.abs(q[common].astype(np.int32)-ref_codes[common].astype(np.int32)),[.5,.95,.99]).tolist() if common.any() else None
source_sha=hashlib.sha256()
with open(bpy.data.filepath,'rb') as f:
 for chunk in iter(lambda:f.read(4*1024*1024),b''):source_sha.update(chunk)
meta={'source':bpy.data.filepath,'source_sha256':source_sha.hexdigest(),'source_file_bytes':pathlib.Path(bpy.data.filepath).stat().st_size,
 'camera_matrix':camera.tolist(),'lens':s.camera.data.lens,'resolution':[W,H],'device':'CPU','threads':cfg.threads,'intrinsics':[float(fx),float(fy),float(cx),float(cy)],
 'samples':1,'valid':int(valid.sum()),'classes':{str(i):int((sem==i).sum()) for i in range(7)},
 'min_max_axial_m':[float(dep[valid].min()),float(dep[valid].max())],
 'position_agreement':float(good.sum()/valid.sum()),'projection_error_p50_p95_p99_px':np.quantile(err[good],[.5,.95,.99]).tolist(),
 'relative_axial_error_p95':float(np.quantile(np.abs(z[good]-dep[good])/dep[good],.95)),
 **comparison, 'base_pack':str(cfg.base_pack),'base_pack_sha256':base_sha,'scene_id':manifest['id'],
 'geometry_crc':geometry_crc,'payload_crc':zlib.crc32(payload),'sha256':hashlib.sha256(blob).hexdigest(),
 'bytes':len(blob),'zlib9_bytes':len(zlib.compress(blob,9)),'seconds':time.monotonic()-start}
(out/'report.json').write_text(json.dumps(meta,indent=2))
print('DONE',json.dumps(meta),flush=True)
