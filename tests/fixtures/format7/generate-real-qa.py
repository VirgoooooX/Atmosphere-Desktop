"""Local-only Format7 QA: rebind real unchanged visual/depth assets from existing packs.
Never publish the derived files; original packages are read-only. No depth pixels are regenerated."""
from pathlib import Path
import argparse,json,struct,zlib,hashlib
def crc(b): return zlib.crc32(b)&0xffffffff
def read(p):
    raw=p.read_bytes()
    assert struct.unpack_from('<I',raw)[0]==crc(raw[4:])
    end=raw.index(b'\n',4,4096);m=json.loads(raw[4:end]);i=end+1
    blobs={}
    for n,l in zip(m['layers']+m['masks'],m['lengths']):
        blobs[n]=raw[i:i+l];i+=l
    anchors={}
    image_crc=crc(raw[end+1:i])
    for a in m['depth']['anchors']:
        b=raw[i:i+a['length']];i+=a['length']
        assert crc(bytes([a['snow']])+b)==a['crc32']
        assert struct.unpack_from('<I',b,16)[0]==image_crc
        assert struct.unpack_from('<I',b,20)[0]==crc(b[24:])
        anchors[a['snow']]=b
    ice=raw[i:]
    if 'frozen' in m:
        assert len(ice)==m['frozen']['length'] and crc(ice)==m['frozen']['crc32']
    else: assert not ice
    return m,blobs,anchors,ice
def adapt(src,dst,sparse):
    m,blobs,anchors,ice=read(src)
    assert m['format'] in [5,6]
    m['format']=7
    m['seasons']={'mode':'discrete','schedule':[301,601,901,1201]}
    m['masks']=[n for n in m['masks'] if n!='snowfield']
    if sparse:
        assert not ice
        keep={'clear','spring','winter','night','snow-thin','snow','sky','snow-sky'}
        m['layers']=[n for n in m['layers'] if n in keep]
        m['id']='qa-v7-sparse-depth';m['name']='QA sparse real depth'
        anchors.pop(50)
    ordered=[blobs[n] for n in m['layers']+m['masks']]
    m['lengths']=[len(x) for x in ordered]
    visual=b''.join(ordered);vc=crc(visual)
    depth=[];descs=[]
    for snow,blob in sorted(anchors.items()):
        b=bytearray(blob);struct.pack_into('<I',b,16,vc)
        assert b[24:]==blob[24:]
        descs.append({'snow':snow,'length':len(b),'crc32':crc(bytes([snow])+b)})
        depth.append(bytes(b))
    m['depth']['anchors']=descs
    body=json.dumps(m,ensure_ascii=False,separators=(',',':')).encode()+b'\n'+visual+b''.join(depth)+ice
    out=struct.pack('<I',crc(body))+body
    assert len(out)<=64*1024*1024 and not dst.exists()
    dst.parent.mkdir(parents=True,exist_ok=True);dst.write_bytes(out)
    print(dst.name,len(out),hashlib.sha256(out).hexdigest(),[x['snow'] for x in descs])
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('source',type=Path);p.add_argument('out',type=Path);p.add_argument('--sparse',action='store_true');a=p.parse_args()
    adapt(a.source,a.out,a.sparse)
