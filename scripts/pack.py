"""Build sparse Format 7 from Studio WebP files. Keeps existing root/prefix naming."""
import argparse, json, pathlib, zlib, datetime
from PIL import Image

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("root", type=pathlib.Path)
parser.add_argument("id")
parser.add_argument("name")
parser.add_argument("version", type=int)
parser.add_argument("output", type=pathlib.Path)
parser.add_argument("--prefix", help="Studio filename prefix (defaults to scene ID)")
parser.add_argument("--sky", type=pathlib.Path)
parser.add_argument("--snow-sky", type=pathlib.Path)
parser.add_argument("--snowfield", type=pathlib.Path, help="Legacy argument; unsupported for v7")
parser.add_argument("--seasons", choices=("blend","discrete"), default="blend")
parser.add_argument("--schedule", type=int, nargs=4, metavar=("SPRING","SUMMER","AUTUMN","WINTER"))
args = parser.parse_args()
if args.snowfield:
    parser.error("snowfield is a legacy layer; Format7 accepts sky and snow-sky only")
if args.schedule is not None and args.seasons != "discrete":
    parser.error("schedule requires discrete season mode")
if args.schedule:
    try:
        for d in args.schedule: datetime.date(2025,d//100,d%100)
        if sorted(set(args.schedule))!=args.schedule: raise ValueError()
    except ValueError: parser.error("schedule must contain four strictly increasing valid MMDD values; no 0229")
if not args.id or len(args.id)>48 or not all(c.isascii() and (c.isalnum() or c=="-") for c in args.id):
    parser.error("invalid id")
if not args.name.strip() or len(args.name.encode())>100 or any(ord(c)<32 or 127<=ord(c)<=159 for c in args.name):
    parser.error("invalid name")
if args.version<1: parser.error("version must be positive")
names="clear spring autumn winter snow mist night snow-thin snow-medium snow-overcast snow-night snow-thin-overcast snow-medium-overcast snow-thin-night snow-medium-night overcast winter-overcast winter-night spring-overcast spring-night autumn-overcast autumn-night".split()
def default_path(n): return args.root / f"{args.prefix or args.id}-{n}-v1.webp"
slots={n:default_path(n) for n in names if default_path(n).is_file()}
if "clear" not in slots: parser.error(f"missing clear: {default_path('clear')}")
for base,extras in [("spring",("spring-overcast","spring-night")),("autumn",("autumn-overcast","autumn-night")),("winter",("winter-overcast","winter-night")),("snow",("snow-overcast","snow-night")),("snow-thin",("snow-thin-overcast","snow-thin-night")),("snow-medium",("snow-medium-overcast","snow-medium-night"))]:
    for e in extras:
        if e in slots and base not in slots: parser.error(f"{slots[e]} requires {default_path(base)}")
masks={}
for n,explicit in (("sky",args.sky),("snow-sky",args.snow_sky)):
    path=explicit or default_path(n)
    if explicit or path.is_file(): masks[n]=path
if "snow-sky" in masks and ("sky" not in masks or not any(n in slots for n in ("snow","snow-thin","snow-medium"))): parser.error("snow-sky requires sky and at least one snow layer")
data=[]; dims=None; total=0
for n,path in list(slots.items())+list(masks.items()):
    size=path.stat().st_size
    if size<=0 or total+size>64*1024*1024: parser.error("empty file or package exceeds 64MiB")
    with Image.open(path) as im:
        if im.format!="WEBP" or getattr(im,"is_animated",False): parser.error(f"{path}: requires static WebP")
        if dims is None: dims=im.size
        if im.size!=dims or not (0<dims[0]<=3840 and 0<dims[1]<=2160): parser.error(f"{path}: dimensions {im.size} differ from clear or exceed 3840x2160")
        if im.getexif().get(274,1)!=1: parser.error(f"{path}: normalize EXIF orientation before packaging")
        im.load()
    b=path.read_bytes()
    if len(b)!=size: parser.error(f"{path}: source changed during packaging")
    data.append(b);total+=size
manifest=dict(format=7,id=args.id,name=args.name.strip(),version=args.version,exposure=1,layers=list(slots),masks=list(masks),lengths=list(map(len,data)))
if args.seasons=="discrete": manifest["seasons"]={"mode":"discrete","schedule":args.schedule or [301,601,901,1201]}
header=json.dumps(manifest,ensure_ascii=False,separators=(",",":")).encode()
if len(header)+5>4096: parser.error("header exceeds 4096 bytes")
body=header+b"\n"+b"".join(data)
if len(body)+4>64*1024*1024: parser.error("package exceeds 64MiB")
# Never leave a partially written target or replace an existing user package.
with args.output.open("xb") as f: f.write(zlib.crc32(body).to_bytes(4,"little")+body)
print(f"Format7 {dims[0]}x{dims[1]}, {len(slots)} color and {len(masks)} mask slots, {len(body)+4} bytes")
