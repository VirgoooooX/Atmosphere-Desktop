"""Snapshot the seven images and optional masks from a local Studio images directory."""
import argparse, json, pathlib, zlib

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("root", type=pathlib.Path)
parser.add_argument("id")
parser.add_argument("name")
parser.add_argument("version", type=int)
parser.add_argument("output", type=pathlib.Path)
parser.add_argument("--prefix", help="Studio filename prefix (defaults to scene ID)")
parser.add_argument("--sky", type=pathlib.Path)
parser.add_argument("--snowfield", type=pathlib.Path)
args = parser.parse_args()
masks = {key: path for key, path in (("sky", args.sky), ("snowfield", args.snowfield)) if path}
layers = "clear spring autumn winter snow mist night".split()
data = [(args.root / f"{args.prefix or args.id}-{key}-v1.webp").read_bytes() for key in layers]
data.extend(path.read_bytes() for path in masks.values())
manifest = dict(format=2, id=args.id, name=args.name, version=args.version,
                exposure=1, layers=layers, masks=list(masks), lengths=list(map(len, data)))
body = json.dumps(manifest).encode() + b"\n" + b"".join(data)
args.output.write_bytes(zlib.crc32(body).to_bytes(4, 'little') + body)
